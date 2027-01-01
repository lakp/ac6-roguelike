//! Records what the game does.

use crate::death;
use crate::debug::{self, Award, WeakEnemies, Winner};
use crate::dismiss::Dismisser;
use crate::log;
use crate::photo;
use crate::rewards::{self, Giver};
use crate::start::{self, Reset};
use crate::wipe;
use ac6rl_core::catalogue;
use ac6rl_core::config::{Config, Rewards};
use ac6rl_core::esd;
use ac6rl_core::flags::{self, Snapshot};
use ac6rl_core::inventory::Inventory;
use ac6rl_core::item::ItemId;
use ac6rl_core::loghunt::{Reward, Sources};
use ac6rl_core::memory::Memory;
use ac6rl_core::menus;
use ac6rl_core::mission::{self, Earned};
use ac6rl_core::params::{self, Tables, Unlock};
use ac6rl_core::pause::{ARENA, Gate, Opening};
use ac6rl_core::photo::{Flags as PhotoFlags, START_BYTES};
use ac6rl_core::pool;
use ac6rl_core::reset::{Endings, GARAGE};
use ac6rl_core::start::{FIRST_MISSION, first_visit, has_frame, is_cleared, is_kit, playthrough};
use ac6rl_core::watch::{Muter, Verdict, ranges};
use ac6rl_core::wipe as wiped;
use ac6rl_game::capture::Capture;
use ac6rl_game::commands;
use ac6rl_game::crash::{self, Fault};
use ac6rl_game::grants::{self, Call, Layer};
use ac6rl_game::hook;
use ac6rl_game::locate::{
    self, ADD_FROM_CHEST, ADD_ITEM, ANNOUNCE_ITEM, CLEAR_PROGRESS, CREATE_STEP, EMPTY_CHEST, EQUIP, EVENT_FLAG_MAN,
    Found, GAME_DATA_MAN, GIVE_FIXED, GIVE_LOGHUNT, LOGHUNT_GROW, LOGHUNT_STATE, NEW_ENTRY, NEW_GAME, REMOVE_ITEM,
    REQUEST_MENU, RESET_PLAYER, REWARD_POPUP, RUN_WINDOW, SET_HEALTH, START_PHOTO,
};
use ac6rl_game::loghunt::Functions;
use ac6rl_game::menu::{self, Step};
use ac6rl_game::module::{GameModule, game_version};
use ac6rl_game::objects;
use ac6rl_game::popup;
use ac6rl_game::process::Process;
use ac6rl_game::protection;
use ac6rl_game::records::Records;
use ac6rl_game::scripts;
use ac6rl_game::start::Functions as StartFunctions;
use ac6rl_game::story::{self, Story};
use ac6rl_game::trace;
use ac6rl_game::window::{self, Hotkey};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_F1, VK_F2, VK_F3, VK_F4, VK_F9};

const INPUT_INTERVAL: Duration = Duration::from_millis(30);
const SINGLETON_INTERVAL: Duration = Duration::from_secs(5);
/// More changes than this at once means a save was loaded or reset: summarise them.
const BULK_FLAGS: usize = 150;
const BULK_WORDS: usize = 48;
const WATCHED_BYTES: usize = 0x200;

/// Objects the game keeps mission and arena state in. Their layouts are unknown.
const STATE_SINGLETONS: [&str; 5] = [
    "CSMissionMan",
    "CSMissionFlagMan",
    "CSArenaManager",
    "CSEventState",
    "CSDlc",
];
/// Clocks, AP and energy, which change constantly.
const NOISE: [(&str, usize); 4] = [
    ("GameDataMan", 0x114),
    ("GameDataMan", 0x11C),
    ("PlayerGameData", 0x10),
    ("PlayerGameData", 0x3C),
];

/// From here on `CSMissionMan` holds pointers and reused memory.
const MISSION_MAN_BYTES: usize = 0x20;

/// How much of `PlayerGameData` to compare before and after the story began anew.
const PLAYER_BYTES: usize = 0x1A00;

/// The list, its count, and nothing after it.
const POPUP_BYTES: usize = 0x58;

/// In `GameDataMan`: the count of playthroughs, from 0.
const PLAYTHROUGH: u64 = 0x170;
/// Row of the current mission in `MissionParam`, or -1. The garage has one too.
const CURRENT_MISSION: u64 = 0x24;
/// Functions to save together with those they call, and how many levels of calls to follow:
/// what a reward's popup needs, the game's own way back to a new game, how it decides which Loghunt
/// rewards to give, how it opens photo mode, and how it clears the progress of a save.
const CODE_WANTED: [(&str, u32); 11] = [
    (CLEAR_PROGRESS, 1),
    (START_PHOTO, 1),
    (GIVE_FIXED, 1),
    (REWARD_POPUP, 3),
    (RUN_WINDOW, 1),
    (SET_HEALTH, 1),
    (ADD_FROM_CHEST, 1),
    (NEW_GAME, 2),
    (GIVE_LOGHUNT, 2),
    (EQUIP, 2),
    (REMOVE_ITEM, 1),
];
/// The window with the garage's menu. It opens when the player can start to use it.
const GARAGE_MENU: &str = "01_GarageTopMenu";
/// The window with the menu that pauses a mission, and the failure menu. It is not known yet how it
/// offers to restart.
const MAIN_MENU: &str = "01_MainMenu";
/// The one with the results of an arena fight. It opened after every fight won so far, and after none lost.
const ARENA_RESULTS: &str = "02_NpcArenaResult";
/// The one with the results of a mission. It adds the COAM earned.
const RESULTS: &str = "02_MissionResult";
/// Set when the one for the arena opens.
static ARENA_RESULTS_OPENED: AtomicBool = AtomicBool::new(false);
/// Set when the garage's window opens.
static GARAGE_MENU_OPENED: AtomicBool = AtomicBool::new(false);
/// Set by F9: what was muted gets logged again.
static UNMUTE: [AtomicBool; 3] = [const { AtomicBool::new(false) }; 3];
/// Time for a mission's scripts to load after it becomes the current one.
const SCRIPT_DELAY: Duration = Duration::from_secs(10);

pub fn run(config: &Config) {
    let cfg = &config.diagnostics;
    log!(
        "game executable version: {}",
        game_version().as_deref().unwrap_or("unknown")
    );
    let Some(module) = GameModule::current() else {
        log!("ERROR: could not read the game's executable header");
        return;
    };
    log!("module size {:#x}, {} code section(s)", module.size, module.code.len());

    let start = Instant::now();
    while !window::exists() && start.elapsed() < cfg.window_timeout {
        std::thread::sleep(Duration::from_millis(250));
    }
    let mut code = CodeSaver::new(cfg.save_code);
    let reset = replace_start(&module, &mut code, cfg.startup_delay);

    let started = Instant::now();
    let mut found = locate::scan(&module);
    // Its first bytes are different now.
    found.insert(RESET_PLAYER, reset);
    log!("--- functions (scan took {} ms)", started.elapsed().as_millis());
    for (name, f) in &found {
        log_site(&module, name, f);
    }
    // Before the hooks, which overwrite the start of a function.
    for (name, depth) in CODE_WANTED {
        if let Some(address) = found.get(name).and_then(Found::unique) {
            log!("code of {name}: {} functions saved", code.save(&module, address, depth));
        }
    }
    let checks = protection::checks(&module);
    log!("copy protection: {checks:?}");
    if checks.active() {
        log!("WARNING: copy protection is active. Set disable_arxan = true in the .me3 file");
    }
    let handler = block_fixed_parts(&module, &found);
    let story = handler.and_then(|h| prepare_deaths(&module, &found, h));
    replace_rewards(&module, &found, config.rewards);
    let code = Arc::new(Mutex::new(code));
    if cfg.hook_grants {
        install_hooks(&module, &found, &code);
        observe_requests(&module, &found, &code);
    }
    match handler.filter(|_| cfg.hook_grants) {
        Some(handler) => {
            if config.block_pause_menu {
                prepare_photo(&found);
            }
            guard_menus(&module, handler, &code, config.block_pause_menu);
        }
        None => log!("ERROR: the pause menu opens as usual, and so does the arena's failure menu"),
    }

    log!(
        "a death also resets chests and progress (wipe_ng_plus_progress): {}",
        config.wipe_ng_plus_progress
    );
    let records = config.wipe_ng_plus_progress.then(|| find_records(&module, &found));
    let mut watcher = Watcher::new(config, module, found);
    watcher.code_to_save = handler.zip(story).map(|(handler, story)| (handler, story, code));
    watcher.records = records.flatten();
    let mut award = Hotkey::new(VK_F1);
    let mut win = Hotkey::new(VK_F2);
    let mut weak = Hotkey::new(VK_F3);
    let mut reset = Hotkey::new(VK_F4);
    let mut marker = Hotkey::new(VK_F9);
    let mut dismisser = Dismisser::default();
    let mut marks = 0;
    let mut next_poll = Instant::now();
    log!("--- watching. Press F9 in game to add a numbered marker.");
    if config.debug_keys {
        log!("--- testing keys: F1 awards a part, F2 wins the mission, F3 toggles weak enemies, F4 resets the parts");
    }
    loop {
        std::thread::sleep(INPUT_INTERVAL);
        dismisser.step();
        let _ = catch_unwind(AssertUnwindSafe(|| watcher.poll_restart()));
        if GARAGE_MENU_OPENED.swap(false, Relaxed) {
            let _ = catch_unwind(AssertUnwindSafe(|| watcher.enter_garage()));
        }
        let marked = marker.pressed();
        if marked || Instant::now() >= next_poll {
            let started = Instant::now();
            // A panic is already logged by the panic hook; keep watching.
            let _ = catch_unwind(AssertUnwindSafe(|| watcher.poll()));
            // Never spend more than a fifth of the time reading.
            next_poll = Instant::now() + cfg.poll_interval.max(started.elapsed() * 4);
        }
        // Read the keys every time, so that a press is not remembered for later.
        for (key, action) in [
            (&mut award, Watcher::award_part as fn(&mut Watcher)),
            (&mut win, Watcher::win_mission),
            (&mut weak, Watcher::toggle_weak_enemies),
            (&mut reset, Watcher::reset_parts),
        ] {
            if key.pressed() && config.debug_keys {
                let _ = catch_unwind(AssertUnwindSafe(|| action(&mut watcher)));
            }
        }
        if marked {
            marks += 1;
            log!("===== MARKER {marks} =====");
            UNMUTE.iter().for_each(|u| u.store(true, Relaxed));
            watcher.flag_muter.reset();
            watcher.word_muter.reset();
            watcher.flow_muter.reset();
            let _ = catch_unwind(AssertUnwindSafe(|| watcher.log_state()));
            watcher.save_scripts("marker");
        }
    }
}

/// Makes new games start with the kit. The game gets its start ready before the title screen, a few
/// seconds after its window opens, so this cannot wait for the rest. Takes as long as `delay`.
fn replace_start(module: &GameModule, code: &mut CodeSaver, delay: Duration) -> Found {
    const RETRY: Duration = Duration::from_millis(250);
    let start = Instant::now();
    let left = || delay.saturating_sub(start.elapsed());
    let found = loop {
        let found = locate::find(module, RESET_PLAYER);
        if found.unique().is_some() || left().is_zero() {
            break found;
        }
        std::thread::sleep(RETRY.min(left()));
    };
    match found.unique().filter(|f| module.is_code(*f)) {
        Some(function) => {
            let saved = code.save(module, function, 1);
            log!("code of {RESET_PLAYER}: {saved} functions saved");
            // SAFETY: the pattern identified exactly one place, inside the game's code.
            match unsafe { start::replace_start(function) } {
                Ok(()) => log!("{RESET_PLAYER} hook: installed"),
                Err(e) => log!("ERROR: {RESET_PLAYER} hook: failed, {e}"),
            }
        }
        None => log!("ERROR: a new game starts as in the unmodded game, {RESET_PLAYER} was not found with certainty"),
    }
    std::thread::sleep(left());
    found
}

/// Stops the game from giving parts at fixed points in the story. Returns the function that handles
/// the state machines' commands, if those are filtered now.
fn block_fixed_parts(module: &GameModule, found: &BTreeMap<&str, Found>) -> Option<u64> {
    let function = found.get(GIVE_FIXED).and_then(Found::unique);
    let Some(function) = function.filter(|f| module.is_code(*f)) else {
        log!("ERROR: fixed parts are not blocked, {GIVE_FIXED} was not found with certainty");
        return None;
    };
    let allow = |item| {
        let allowed = pool::may_be_fixed(item);
        log!("FIXED {item}: {}", if allowed { "allowed" } else { "BLOCKED" });
        allowed
    };
    // The game also gives the parts of each DLC the player owns, on any visit to the garage, without a
    // command. The function itself has to refuse those.
    // SAFETY: the pattern identified exactly one place, inside the game's code.
    match unsafe { grants::filter_fixed(function, Box::new(allow)) } {
        Ok(()) => log!("{GIVE_FIXED} hook: installed, the parts of DLCs are blocked"),
        Err(e) => log!("ERROR: {GIVE_FIXED} hook: failed, the parts of DLCs are not blocked, {e}"),
    }
    // This changes no code, so the game cannot undo it.
    // SAFETY: as above.
    let filtered = unsafe { commands::filter_items(module, function, Box::new(allow), Box::new(command_observer())) };
    match &filtered {
        Ok(at) => {
            log!(
                "fixed parts are blocked, in the table at +{:#x} for +{:#x}",
                module.rva(at.entry),
                module.rva(at.handler)
            );
            let others: Vec<_> = at.others.iter().map(|f| format!("+{:#x}", module.rva(*f))).collect();
            if !others.is_empty() {
                log!("{GIVE_FIXED} has other callers too: {}", others.join(", "));
            }
            return Some(at.handler);
        }
        Err(e) => log!("ERROR: fixed parts: the command could not be filtered, {e}"),
    }
    None
}

/// Finds what clears the arena record, the Loghunt and OS Tuning.
fn find_records(module: &GameModule, found: &BTreeMap<&str, Found>) -> Option<Records> {
    let clear_all = found.get(CLEAR_PROGRESS).and_then(Found::unique);
    let records = clear_all.ok_or(format!("{CLEAR_PROGRESS} was not found with certainty"));
    match records.and_then(|f| Records::find(module, f)) {
        Ok(records) => {
            let at = records.functions().map(|f| format!("+{:#x}", module.rva(f)));
            log!("a full wipe clears arena, Loghunt and OS Tuning with {}", at.join(" "));
            Some(records)
        }
        Err(e) => {
            log!("ERROR: a full wipe keeps arena, Loghunt, OS Tuning and OST chips, {e}");
            None
        }
    }
}

/// Finds what ends a run. `handler` is the function that handles the state machines' commands.
fn prepare_deaths(module: &GameModule, found: &BTreeMap<&str, Found>, handler: u64) -> Option<Story> {
    let story = Story::find(module, handler);
    let game_data = found.get(GAME_DATA_MAN).and_then(Found::unique);
    match story.and_then(|s| Ok((s, game_data.ok_or("the player's data was not found")?))) {
        Ok((story, game_data)) => {
            log!(
                "deaths: a lost mission starts the story anew, with +{:#x}",
                module.rva(story.restart)
            );
            death::prepare(story, game_data);
            Some(story)
        }
        Err(e) => {
            log!("ERROR: deaths: the failure menu stays, {e}");
            None
        }
    }
}

/// Watches the state machines' commands: logs them, and replaces the one that opens the failure menu.
fn command_observer() -> impl Fn(i32, &dyn Fn() -> Vec<Option<i32>>) -> bool + Send + Sync {
    let log = command_logger();
    move |number, values| {
        log(number, values);
        death::check_command(number, values, current_row)
    }
}

/// Row of the current mission, for the game's thread.
fn current_row() -> Option<i32> {
    let slot = locate::singletons().get("CSEventState").copied()?;
    Process.i32(Process.ptr(slot)? + CURRENT_MISSION)
}

/// Logs the first few uses of each command of the state machines.
fn command_logger() -> impl Fn(i32, &dyn Fn() -> Vec<Option<i32>>) + Send + Sync {
    const LOGGED: u32 = 12;
    let muter = Mutex::new(Muter::new(LOGGED));
    move |number, values| {
        let mut muter = muter.lock().unwrap_or_else(PoisonError::into_inner);
        if UNMUTE[0].swap(false, Relaxed) {
            muter.reset();
        }
        let last = match muter.check(number) {
            Verdict::Skip => return,
            Verdict::Log => "",
            Verdict::LogLast => " (muted from now on)",
        };
        drop(muter);
        let text = |v: Option<i32>| v.map_or("?".into(), |v| v.to_string());
        let values: Vec<_> = values().into_iter().map(text).collect();
        log!("COMMAND {number} [{}]{last}", values.join(", "));
    }
}

/// Finds what opens photo mode, which takes the place of the pause menu.
fn prepare_photo(found: &BTreeMap<&str, Found>) {
    let code = found.get(START_PHOTO).and_then(Found::unique);
    let flags = code.and_then(|at| PhotoFlags::read(&Process.bytes(at, START_BYTES)?));
    match flags {
        Some(flags) => {
            log!("photo mode: opens instead of the pause menu, with {flags:x?}");
            photo::prepare(flags);
        }
        None => log!("ERROR: photo mode does not open instead of the pause menu, its flag was not found"),
    }
}

/// Keeps the pause menu from opening, if that is wanted, and the results after a death. Starts the story anew when
/// an arena fight is lost, instead of showing the failure menu. No command opens that one in the arena.
fn guard_menus(module: &GameModule, handler: u64, code: &Arc<Mutex<CodeSaver>>, block_pause: bool) {
    /// In a step: the object that makes its window.
    const MAKER: u64 = 0xA8;
    const LOGGED: u32 = 50;
    let Some(&function) = story::results_and_menu(module, handler).get(1) else {
        log!("ERROR: the pause menu opens as usual, the failure menu's function was not found");
        return;
    };
    let gate = Arc::new(Mutex::new(Gate::new(block_pause)));
    let record = trace_saver(module, code, "  opened by");
    let asked = Arc::clone(&gate);
    let observer = move |[_, kind, b, c]: [u64; 4], callers| {
        let row = current_row();
        log!("FAILURE MENU asked for with [{kind:x}, {b:x}, {c:x}], mission row {row:?}");
        record(callers);
        // In missions, the command was replaced already if it can be.
        let fight = row.filter(|row| ARENA.contains(row) && kind as i32 == 1);
        let hidden = fight.is_some_and(|row| death::begin(&format!("arena fight {row} was lost")));
        let mut gate = asked.lock().unwrap_or_else(PoisonError::into_inner);
        gate.failure_menu(row, hidden, Instant::now());
    };
    // SAFETY: the code for commands calls it with four whole numbers.
    match unsafe { trace::observe::<0>(function, Box::new(observer)) } {
        Ok(()) => log!("failure menu hook: installed at +{:#x}", module.rva(function)),
        // Without it, the two menus cannot be told apart.
        Err(e) => return log!("ERROR: the pause menu opens as usual, the failure menu hook failed, {e}"),
    }
    let makers = maker_saver(module, code);
    let last = Mutex::new((None, Muter::new(LOGGED)));
    popup::guard(move |step| {
        let name = movie(step);
        if name == RESULTS && death::hides_results() {
            log!("MENU {RESULTS} stays closed, mission row {:?}", current_row());
            return Opening::Refuse;
        }
        if name != MAIN_MENU {
            return Opening::Allow;
        }
        let row = current_row();
        let opening = gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .open(row, Instant::now());
        // One that has to wait is asked about in each frame.
        let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
        let again = last.0.replace((step, opening)) == Some((step, opening)) && opening == Opening::Wait;
        if !again && last.1.check(opening) != Verdict::Skip {
            log!("MENU {MAIN_MENU} is about to open, mission row {row:?}: {opening:?}");
            let _ = Process
                .ptr(step + MAKER)
                .and_then(|m| Process.ptr(m))
                .map(|t| makers.send(t));
        }
        // Nothing is to hold up the way to the garage.
        if opening == Opening::Photo && !death::running() {
            photo::open();
        }
        opening
    });
    log!("pause menu: {}", if block_pause { "blocked" } else { "opens as usual" });
}

/// Saves the code that makes menus, on another thread. It is sent the classes of the objects that make their
/// windows, which only the code that asks for a menu uses.
fn maker_saver(module: &GameModule, code: &Arc<Mutex<CodeSaver>>) -> std::sync::mpsc::Sender<u64> {
    const MOST: usize = 40;
    let (game, code) = (module.clone(), Arc::clone(code));
    let (classes, new_classes) = std::sync::mpsc::channel::<u64>();
    std::thread::spawn(move || {
        let mut seen = BTreeSet::new();
        for table in new_classes {
            if !game.contains(table) || !seen.insert(table) {
                continue;
            }
            let makers = locate::users(&game, &[table]);
            let callers: BTreeSet<_> = makers.iter().flat_map(|m| locate::callers(&game, *m)).collect();
            let list = |places: &BTreeSet<u64>| {
                let places: Vec<_> = places
                    .iter()
                    .take(MOST)
                    .map(|p| format!("+{:#x}", game.rva(*p)))
                    .collect();
                places.join(" ")
            };
            log!(
                "menu made by class +{:#x}, used at [{}], called from [{}]",
                game.rva(table),
                list(&makers),
                list(&callers)
            );
            let mut code = code.lock().unwrap_or_else(PoisonError::into_inner);
            code.save_class(&game, table, 1);
            for function in makers.into_iter().take(MOST).chain(callers.into_iter().take(MOST)) {
                code.save(&game, function, 2);
            }
        }
    });
    classes
}

/// Records who asks for menus. For the pause menu, that should lead to where the game checks its button.
fn observe_requests(module: &GameModule, found: &BTreeMap<&str, Found>, code: &Arc<Mutex<CodeSaver>>) {
    const MOST: u32 = 60;
    let Some(function) = known(module, found, REQUEST_MENU, REQUEST_MENU_AT) else {
        log!("{REQUEST_MENU} hook: skipped, the function was not found with certainty");
        return;
    };
    let record = trace_saver(module, code, "MENU asked for by");
    let seen = Mutex::new((Muter::new(1), 0));
    let observer = move |_: [u64; 4], callers: Vec<u64>| {
        let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
        if seen.1 < MOST && seen.0.check(callers.clone()) != Verdict::Skip {
            seen.1 += 1;
            record(callers);
        }
    };
    // SAFETY: the pattern identified one place, inside the game's code, and the function has five parameters.
    match unsafe { trace::observe::<1>(function, Box::new(observer)) } {
        Ok(()) => log!("{REQUEST_MENU} hook: installed"),
        Err(e) => log!("{REQUEST_MENU} hook: failed, {e}"),
    }
}

/// One of the game's functions. `at` is where it is on 1.09.1, in case others look the same.
fn known(module: &GameModule, found: &BTreeMap<&str, Found>, name: &str, at: u64) -> Option<u64> {
    let found = found.get(name)?;
    let expected = module.base + at;
    let expected = found.targets.contains(&expected).then_some(expected);
    found.unique().or(expected).filter(|f| module.is_code(*f))
}

/// Logs the return addresses it is sent, and saves the code there, on another thread.
fn trace_saver(
    module: &GameModule,
    code: &Arc<Mutex<CodeSaver>>,
    why: &'static str,
) -> impl Fn(Vec<u64>) + Send + Sync + 'static {
    const CALLERS: usize = 16;
    let (game, code) = (module.clone(), Arc::clone(code));
    let (traces, new_traces) = std::sync::mpsc::channel::<Vec<u64>>();
    std::thread::spawn(move || {
        for trace in new_traces {
            let callers: Vec<_> = trace.into_iter().filter(|c| game.contains(*c)).take(CALLERS).collect();
            let places: Vec<_> = callers.iter().map(|c| format!("+{:#x}", game.rva(*c))).collect();
            log!("{why} {}", places.join(" < "));
            for caller in callers {
                // Others may be waiting for it.
                let mut code = code.lock().unwrap_or_else(PoisonError::into_inner);
                code.save(&game, caller, 1);
            }
        }
    });
    move |trace| drop(traces.send(trace))
}

/// Makes chests and Loghunt give random parts.
fn replace_rewards(module: &GameModule, found: &BTreeMap<&str, Found>, rewards: Rewards) {
    let function = |name| found.get(name).and_then(Found::unique).filter(|f| module.is_code(*f));
    let game_data = found.get(GAME_DATA_MAN).and_then(Found::unique);
    let Some((award, game_data)) = function(ANNOUNCE_ITEM).zip(game_data) else {
        log!("ERROR: chests and Loghunt are unchanged, what giving parts takes was not found with certainty");
        return;
    };
    let giver = Giver {
        award: Award(award),
        game_data,
        rewards,
    };
    let need = |name| function(name).ok_or(format!("{name} was not found with certainty"));
    let chests = || {
        // SAFETY: the pattern identified exactly one place, inside the game's code.
        unsafe { giver.replace_chests(need(EMPTY_CHEST)?) }
    };
    let loghunt = || {
        let functions = Functions {
            give_all: need(GIVE_LOGHUNT)?,
            state: need(LOGHUNT_STATE)?,
            grow: need(LOGHUNT_GROW)?,
        };
        let flags = found.get(EVENT_FLAG_MAN).and_then(Found::unique);
        let flags = flags.ok_or("the event flags were not found with certainty")?;
        // SAFETY: as above.
        unsafe { giver.replace_loghunt(functions, flags) }
    };
    for (name, result) in [(EMPTY_CHEST, chests()), (GIVE_LOGHUNT, loghunt())] {
        match result {
            Ok(()) => log!("{name} hook: installed, its parts are replaced"),
            Err(e) => log!("ERROR: {name} hook: failed, {e}"),
        }
    }
}

/// Reports changes that the game has undone, and makes them again.
fn check_hooks(module: &GameModule, when: &str) {
    for address in hook::repair() {
        log!(
            "HOOK at +{:#x} was undone by the game, seen {when}, installed again",
            module.rva(address)
        );
    }
}

fn log_site(module: &GameModule, name: &str, f: &Found) {
    let targets: Vec<_> = f
        .targets
        .iter()
        .take(8)
        .map(|&t| {
            let bytes = Process.bytes(t, 8).unwrap_or_default();
            let hex: Vec<_> = bytes.iter().map(|b| format!("{b:02X}")).collect();
            format!("+{:#x} [{}]", module.rva(t), hex.join(" "))
        })
        .collect();
    let verdict = match f.targets.len() {
        0 => "NOT FOUND",
        1 => "ok",
        _ => "AMBIGUOUS",
    };
    log!("{name}: {verdict}, {} match(es): {}", f.matches, targets.join(", "));
}

/// Writes the machine code of functions to a file: one line for each, with its relative address
/// and its bytes.
struct CodeSaver {
    capture: Capture,
    file: Option<File>,
}

impl CodeSaver {
    fn new(enabled: bool) -> Self {
        Self {
            capture: Capture::default(),
            file: enabled.then(|| log::side_file("ac6-roguelike.code.txt").ok()).flatten(),
        }
    }

    /// Saves a function and those it calls, up to `depth` levels down, and returns how many.
    fn save(&mut self, game: &GameModule, root: u64, depth: u32) -> usize {
        let Some(file) = &mut self.file else { return 0 };
        let functions = self.capture.tree(game, root, depth);
        Self::write(file, game, &functions)
    }

    /// Saves the functions of a class in the same way.
    fn save_class(&mut self, game: &GameModule, table: u64, depth: u32) -> usize {
        let Some(file) = &mut self.file else { return 0 };
        let functions = self.capture.class(game, table, depth);
        Self::write(file, game, &functions)
    }

    fn write(file: &mut File, game: &GameModule, functions: &[(u64, Vec<u8>)]) -> usize {
        for (start, bytes) in functions {
            let _ = writeln!(file, "{:x} {}", game.rva(*start), hex(bytes));
        }
        functions.len()
    }
}

/// Saves the code for what is still unknown about deaths: how the menus that pause a mission or follow
/// a loss are made, and what goes back to the garage. Takes seconds, so this runs on its own thread.
fn save_menu_code(module: GameModule, handler: u64, story: Story, slots: [Option<u64>; 2], code: &Mutex<CodeSaver>) {
    let started = Instant::now();
    let save = |why: &str, functions: Vec<u64>, depth: u32| {
        let saved = functions.iter().map(|f| {
            // Others may be waiting for it.
            let mut code = code.lock().unwrap_or_else(PoisonError::into_inner);
            code.save(&module, *f, depth)
        });
        let saved: usize = saved.sum();
        let names: Vec<_> = functions
            .iter()
            .take(40)
            .map(|f| format!("+{:#x}", module.rva(*f)))
            .collect();
        log!(
            "code of {why}: {saved} functions saved, from {} at {}",
            functions.len(),
            names.join(" ")
        );
    };
    const MOST: usize = 400;
    let restart = story.restart;
    save("the story's restart", vec![restart], 4);
    let results = story::results_and_menu(&module, handler);
    for function in &results {
        save("the results or the failure menu", vec![*function], 4);
        save(
            "their callers",
            locate::callers(&module, *function).into_iter().take(MOST).collect(),
            1,
        );
    }
    save(
        "the restart's callers",
        locate::callers(&module, restart).into_iter().collect(),
        1,
    );
    let texts = locate::texts(&module, MAIN_MENU);
    save(
        "the pause menu",
        locate::users(&module, &texts).into_iter().collect(),
        3,
    );
    let slots: Vec<_> = slots.into_iter().flatten().chain([story.manager]).collect();
    let users = locate::users(&module, &slots);
    save("the mission's state", users.into_iter().take(2 * MOST).collect(), 0);
    save("the commands", vec![handler], 1);
    // One of these sets the flag that opens it.
    let users = photo::slot().map(|slot| locate::users(&module, &[slot]));
    save("photo mode", users.into_iter().flatten().take(MOST).collect(), 0);
    if let Some(table) = story
        .flow()
        .and_then(|f| Process.ptr(f))
        .filter(|t| module.contains(*t))
    {
        let mut code = code.lock().unwrap_or_else(PoisonError::into_inner);
        let saved = code.save_class(&module, table, 1);
        log!(
            "code of class +{:#x}, what follows a mission: {saved} functions saved",
            module.rva(table)
        );
    }
    log!("the menus' code took {} ms", started.elapsed().as_millis());
}

fn install_hooks(module: &GameModule, found: &BTreeMap<&str, Found>, code: &Arc<Mutex<CodeSaver>>) {
    let step = found.get(CREATE_STEP).and_then(Found::unique);
    match step.filter(|t| module.is_code(*t)) {
        Some(function) => match observe_steps(module, function, code) {
            Ok(()) => log!("{CREATE_STEP} hook: installed"),
            Err(e) => log!("{CREATE_STEP} hook: failed, {e}"),
        },
        None => log!("{CREATE_STEP} hook: skipped, the function was not found with certainty"),
    }
    install_popup(module, found, code);
    let (game, saver) = (module.clone(), Arc::clone(code));
    crash::observe(move |fault| log_fault(&game, &saver, &fault));
    for (name, layer) in [
        (ADD_ITEM, Layer::AddItem),
        (ANNOUNCE_ITEM, Layer::AddItemAnnounced),
        (ADD_FROM_CHEST, Layer::AddFromChest),
        (NEW_ENTRY, Layer::NewEntry),
    ] {
        let target = found.get(name).and_then(Found::unique);
        let Some(target) = target.filter(|t| module.is_code(*t)) else {
            log!("{name} hook: skipped, the function was not found with certainty");
            continue;
        };
        let (game, code) = (module.clone(), Arc::clone(code));
        let observer = move |call: Call| log_call(&game, &code, name, &call);
        // SAFETY: the pattern identified exactly one place, inside the game's code.
        match unsafe { grants::observe(layer, target, observer) } {
            Ok(()) => log!("{name} hook: installed"),
            Err(e) => log!("{name} hook: failed, {e}"),
        }
    }
}

/// Logs a fault in the game's code, and saves the code around it.
fn log_fault(game: &GameModule, code: &Mutex<CodeSaver>, fault: &Fault) {
    let place = |a: u64| match game.contains(a) {
        true => format!("+{:#x}", game.rva(a)),
        false => format!("{a:x}"),
    };
    log!(
        "FAULT at {} accessing {:x}, {}",
        place(fault.code),
        fault.data,
        if fault.during_popup {
            "with a popup open"
        } else {
            "which may be harmless"
        }
    );
    let registers: Vec<_> = fault
        .registers
        .iter()
        .map(|(n, v)| format!("{n}={}", describe(game, *v)))
        .collect();
    log!("  {}", registers.join(", "));
    let callers: Vec<_> = fault
        .stack
        .iter()
        .copied()
        .filter(|a| game.is_code(*a))
        .take(24)
        .collect();
    log!(
        "  stack: {}",
        callers.iter().map(|c| place(*c)).collect::<Vec<_>>().join(" < ")
    );
    if let Ok(mut code) = code.try_lock() {
        for at in std::iter::once(fault.code).chain(callers).filter(|a| game.is_code(*a)) {
            code.save(game, at, 0);
        }
    }
}

/// Where `RUN_WINDOW` is on 1.09.1, in case other functions look the same.
const RUN_WINDOW_AT: u64 = 0xD6_1AF0;
const REQUEST_MENU_AT: u64 = 0xD8_35B0;
/// The same for these.
const EQUIP_AT: u64 = 0x46_E9F0;
const REMOVE_ITEM_AT: u64 = 0x47_5150;

fn install_popup(module: &GameModule, found: &BTreeMap<&str, Found>, code: &Arc<Mutex<CodeSaver>>) {
    let run = known(module, found, RUN_WINDOW, RUN_WINDOW_AT);
    let create = found.get(REWARD_POPUP).and_then(Found::unique);
    let Some((run, create)) = run.zip(create.filter(|c| module.is_code(*c))) else {
        log!("popup: not available, its functions were not found with certainty");
        return;
    };
    let game = module.clone();
    let classes = class_saver(module, code);
    let menus = menu_saver(module);
    let muter = Mutex::new(Muter::new(4));
    let observer = move |event| match event {
        popup::Event::Window { step, window, parent } => {
            let name = movie(step);
            if name == GARAGE_MENU {
                GARAGE_MENU_OPENED.store(true, Relaxed);
            }
            if name == ARENA_RESULTS {
                ARENA_RESULTS_OPENED.store(true, Relaxed);
            }
            let wanted = name == MAIN_MENU;
            if wanted {
                let _ = menus.send((name.clone(), window));
            }
            let verdict = muter.lock().map(|mut m| {
                if UNMUTE[1].swap(false, Relaxed) {
                    m.reset();
                }
                // Different windows can be of the same class.
                m.check(name.clone())
            });
            if !matches!(verdict, Ok(Verdict::Skip)) {
                log!(
                    "WINDOW {name} opened by step {step:x}: {}, parent {}",
                    describe(&game, window),
                    describe(&game, parent)
                );
                let _ = [window, parent].map(|o| Process.ptr(o).map(|table| classes.send(table)));
                if wanted {
                    let held = (1..0x40).filter_map(|i| Process.ptr(window + 8 * i));
                    let tables: BTreeSet<_> = held.filter_map(|o| Process.ptr(o)).collect();
                    for table in tables.into_iter().filter(|t| game.contains(*t)) {
                        log!("  holds an object of +{:#x}", game.rva(table));
                        let _ = classes.send(table);
                    }
                }
            }
        }
        popup::Event::Opened { item, parent } => log!("POPUP opened for {item} in {}", describe(&game, parent)),
        popup::Event::Closed { status } => log!("POPUP closed, status {status:#x}"),
        popup::Event::Refused { item } => log!("POPUP refused by the game for {item}"),
        popup::Event::Lost => log!("POPUP lost, its parent has no windows left"),
    };
    // SAFETY: each pattern identified one place, inside the game's code.
    match unsafe { popup::install(run, create, observer) } {
        Ok(()) => log!("popup: ready"),
        Err(e) => log!("popup: not available, {e}"),
    }
}

/// Saves the code of the classes it is sent, on another thread, because that takes a while.
fn class_saver(module: &GameModule, code: &Arc<Mutex<CodeSaver>>) -> std::sync::mpsc::Sender<u64> {
    let (game, code) = (module.clone(), Arc::clone(code));
    let (classes, new_classes) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut seen = BTreeSet::new();
        for table in new_classes {
            if game.contains(table) && seen.insert(table) {
                let mut code = code.lock().unwrap_or_else(PoisonError::into_inner);
                let saved = code.save_class(&game, table, 1);
                log!("code of class +{:#x}: {saved} functions saved", game.rva(table));
            }
        }
    });
    classes
}

/// Describes the objects behind the windows it is sent, a moment after they opened.
fn menu_saver(module: &GameModule) -> std::sync::mpsc::Sender<(String, u64)> {
    const MOST: usize = 12;
    const OBJECTS: usize = 1500;
    /// Time for the options to appear. The menu stays open at least as long as the player reads it.
    const FILLED: Duration = Duration::from_millis(400);
    let game = module.clone();
    let (menus, new_menus) = std::sync::mpsc::channel::<(String, u64)>();
    std::thread::spawn(move || {
        let mut file = None;
        for (number, (name, window)) in new_menus.iter().take(MOST).enumerate() {
            std::thread::sleep(FILLED);
            let lines = objects::graph(&game, window, OBJECTS);
            if file.is_none() {
                file = log::side_file("ac6-roguelike.menus.txt").ok();
            }
            let Some(file) = &mut file else { return };
            let _ = writeln!(file, "== {number} {name}\n{}", lines.join("\n"));
            log!("menu {number}, {name}: {} objects saved", lines.len());
        }
    });
    menus
}

/// Name of the file with the graphics of a step's window.
fn movie(step: u64) -> String {
    const NAME: u64 = 0x60;
    const LONGEST: usize = 64;
    let Some(name) = Process.ptr(step + NAME) else {
        return "?".into();
    };
    let characters = (0..LONGEST as u64).map_while(|i| Process.bytes(name + 2 * i, 2));
    let characters = characters
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|c| *c != 0);
    char::decode_utf16(characters)
        .map(|c| c.ok().filter(char::is_ascii_graphic).unwrap_or('?'))
        .collect()
}

/// Logs a call, and saves the code of the functions it came through if possible.
fn log_call(game: &GameModule, code: &Mutex<CodeSaver>, name: &str, call: &Call) {
    let callers: Vec<_> = call
        .callers
        .iter()
        .copied()
        .filter(|c| game.contains(*c))
        .take(10)
        .collect();
    let trace: Vec<_> = callers.iter().map(|c| format!("+{:#x}", game.rva(*c))).collect();
    let item = call.item.map(|i| format!(" {i}")).unwrap_or_default();
    log!("CALL {name}{item} x{} from {}", call.quantity, trace.join(" < "));

    // This is the game's thread, so do not wait while other code is being saved.
    if let Ok(mut code) = code.try_lock() {
        for caller in callers {
            code.save(game, caller, 0);
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let digit = |d: u8| char::from(DIGITS[usize::from(d)]);
    bytes.iter().flat_map(|b| [digit(b >> 4), digit(b & 15)]).collect()
}

/// Saves event scripts, each once per session.
#[derive(Debug, Default)]
struct ScriptSaver {
    file: Option<File>,
    /// Hashes, because copies of the scripts would be found by the next search.
    saved: BTreeSet<u64>,
}

impl ScriptSaver {
    /// Writes one line per new script: what prompted the search, address, and contents.
    fn run(&mut self, reason: &str) {
        if self.file.is_none() {
            self.file = log::side_file("ac6-roguelike.scripts.txt").ok();
        }
        let Some(file) = &mut self.file else {
            log!("scripts: could not create the file");
            return;
        };
        let start = Instant::now();
        let (mut seen, mut new) = (0, 0);
        let searched = scripts::search(|addr, bytes| {
            seen += 1;
            let mut hasher = DefaultHasher::new();
            bytes.hash(&mut hasher);
            if self.saved.insert(hasher.finish()) && writeln!(file, "{reason} {addr:x} {}", hex(&bytes)).is_ok() {
                new += 1;
            }
        });
        log!(
            "scripts at {reason}: {seen} found, {new} new, searched {} MB in {} ms",
            searched >> 20,
            start.elapsed().as_millis()
        );
    }
}

/// Saves state machines, each once per session: name, address and contents, one line for each.
#[derive(Debug, Default)]
struct MachineSaver {
    file: Option<File>,
    saved: BTreeSet<String>,
}

impl MachineSaver {
    fn run(&mut self, repository: u64) {
        if self.file.is_none() {
            self.file = log::side_file("ac6-roguelike.machines.txt").ok();
        }
        let Some(file) = &mut self.file else {
            log!("state machines: could not create the file");
            return;
        };
        let found = esd::machines(&Process, repository);
        let mut new = Vec::new();
        for m in &found {
            if self.saved.contains(&m.name) {
                continue;
            }
            let Some(bytes) = Process.bytes(m.address, m.size) else {
                continue;
            };
            if writeln!(file, "{} {:x} {}", m.name, m.address, hex(&bytes)).is_ok() {
                self.saved.insert(m.name.clone());
                new.push(&m.name[..]);
            }
        }
        log!("state machines: {} found, new: [{}]", found.len(), new.join(" "));
    }
}

/// Logs each kind of menu step a few times, and saves the code that creates and runs it.
fn observe_steps(module: &GameModule, function: u64, code: &Arc<Mutex<CodeSaver>>) -> Result<(), String> {
    const LOGGED: u32 = 6;
    let (game, code) = (module.clone(), Arc::clone(code));
    let (steps, new_steps) = std::sync::mpsc::channel::<Step>();
    // On another thread, because following the code takes too long for the game's own.
    std::thread::spawn(move || {
        let mut muter = Muter::new(LOGGED);
        for s in new_steps {
            if UNMUTE[2].swap(false, Relaxed) {
                muter.reset();
            }
            let verdict = muter.check(s.creator);
            if verdict == Verdict::Skip {
                continue;
            }
            let held: Vec<_> = s.held.iter().map(|v| describe(&game, *v)).collect();
            log!(
                "MENU step {} made by +{:#x} from [{}]{}",
                describe(&game, s.step),
                game.rva(s.creator),
                held.join(", "),
                if verdict == Verdict::LogLast {
                    " (muted from now on)"
                } else {
                    ""
                }
            );
            let mut code = code.lock().unwrap_or_else(PoisonError::into_inner);
            code.save(&game, s.creator, 2);
            // The function that runs a step is the third in its table.
            if let Some(run) = Process.ptr(s.step).and_then(|table| Process.ptr(table + 0x10)) {
                code.save(&game, run, 1);
            }
        }
    });
    // SAFETY: the pattern identified exactly one place, inside the game's code.
    unsafe { menu::observe(function, move |s| drop(steps.send(s))) }
}

/// A value from the game's memory: its class if it points to an object, or the number itself.
fn describe(game: &GameModule, value: u64) -> String {
    if game.contains(value) {
        return format!("+{:#x}", game.rva(value));
    }
    match Process.ptr(value).filter(|table| game.contains(*table)) {
        Some(table) => match game.class_of(value) {
            Some(class) => format!("{class} at {value:x}"),
            None => format!("object of +{:#x} at {value:x}", game.rva(table)),
        },
        None => format!("{value:x}"),
    }
}

/// To tell what the player keeps when the story begins anew.
struct Before {
    flags: Snapshot,
    inventory: Inventory,
    player: Vec<u8>,
}

struct Watcher {
    module: GameModule,
    found: BTreeMap<&'static str, Found>,
    max_flag: u32,
    singletons: BTreeMap<String, u64>,
    next_singletons: Instant,
    flags: Option<Snapshot>,
    flag_muter: Muter<u32>,
    inventory: Option<Inventory>,
    words: BTreeMap<&'static str, Vec<u8>>,
    word_muter: Muter<(&'static str, usize)>,
    params_logged: bool,
    mission: Option<i32>,
    /// When to save the current mission's scripts, if that is still to be done.
    scripts_due: Option<Instant>,
    scripts: Option<Arc<Mutex<ScriptSaver>>>,
    weak: WeakEnemies,
    winner: Winner,
    /// Since when the player has been in the garage.
    garage: Option<Instant>,
    /// Whether the garage's menu has opened since then.
    garage_menu: bool,
    popup_overdue: bool,
    earned: Earned,
    /// Loghunt and arena rewards that no results screen showed.
    owed: Vec<Reward>,
    rewards: Rewards,
    lock_menus: bool,
    wipe_progress: bool,
    /// Whether that was done and no mission has begun since.
    wiped: bool,
    records: Option<Records>,
    endings: Endings,
    /// Whether the parts are to be reset in the garage.
    reset_due: bool,
    /// Whether only the garage's menu shows that the player has arrived there.
    wait_for_menu: bool,
    /// What the player had when the story began anew.
    before: Option<Before>,
    flow: Vec<u8>,
    flow_muter: Muter<usize>,
    /// The function for commands, and what else the recording of the menus' code takes.
    code_to_save: Option<(u64, Story, Arc<Mutex<CodeSaver>>)>,
    /// Whether the player's AC has no AP left.
    destroyed: bool,
    machines: Option<MachineSaver>,
}

impl Watcher {
    fn new(config: &Config, module: GameModule, found: BTreeMap<&'static str, Found>) -> Self {
        let cfg = &config.diagnostics;
        Self {
            records: None,
            module,
            found,
            max_flag: cfg.max_flag,
            singletons: BTreeMap::new(),
            next_singletons: Instant::now(),
            flags: None,
            flag_muter: Muter::new(cfg.mute_after),
            inventory: None,
            words: BTreeMap::new(),
            word_muter: Muter::new(cfg.mute_after),
            params_logged: false,
            mission: None,
            scripts_due: None,
            scripts: cfg.save_scripts.then(Arc::default),
            weak: WeakEnemies::default(),
            winner: Winner::default(),
            garage: None,
            garage_menu: false,
            popup_overdue: false,
            earned: Earned::default(),
            owed: Vec::new(),
            rewards: config.rewards,
            lock_menus: config.lock_menus,
            wipe_progress: config.wipe_ng_plus_progress,
            wiped: false,
            endings: Endings::default(),
            reset_due: false,
            wait_for_menu: false,
            before: None,
            flow: Vec::new(),
            flow_muter: Muter::new(cfg.mute_after),
            code_to_save: None,
            destroyed: false,
            machines: cfg.save_scripts.then(MachineSaver::default),
        }
    }

    fn poll(&mut self) {
        self.poll_singletons();
        self.poll_flags();
        self.poll_wins();
        self.poll_ending();
        self.poll_health();
        self.poll_garage();
        self.poll_inventory();
        self.poll_words();
        self.poll_mission();
        if !self.params_logged {
            self.params_logged = self.log_params().is_some();
            if self.params_logged {
                self.lock_menus();
            }
        }
    }

    /// The object behind a singleton, preferring the game's own name for it over a pattern.
    fn instance(&self, names: &[&str], site: Option<&str>) -> Option<u64> {
        let named = names.iter().find_map(|n| self.singletons.get(*n).copied());
        let slot = named.or_else(|| self.found.get(site?)?.targets.first().copied())?;
        Process.ptr(slot)
    }

    fn event_flag_man(&self) -> Option<u64> {
        self.instance(&["CSEventFlagMan"], Some(EVENT_FLAG_MAN))
    }

    fn game_data_man(&self) -> Option<u64> {
        self.instance(&["GameDataMan"], Some(GAME_DATA_MAN))
    }

    fn player_game_data(&self) -> Option<u64> {
        Process.ptr(self.game_data_man()? + 8)
    }

    fn playthrough(&self) -> Option<i32> {
        playthrough(&Process, self.game_data_man()?)
    }

    fn is_first_playthrough(&self) -> bool {
        self.playthrough() == Some(0)
    }

    /// The count of playthroughs goes back to 0 there. An ending passes through the same row.
    fn at_title(&self) -> bool {
        let nowhere = self.current_mission().is_some_and(|row| row < 0);
        nowhere && self.playthrough().is_none_or(|p| p == 0) && !death::running()
    }

    fn current_mission(&self) -> Option<i32> {
        Process.i32(self.instance(&["CSEventState"], None)? + CURRENT_MISSION)
    }

    /// Notes when a mission is won that earns a part.
    fn poll_wins(&mut self) {
        if self.at_title() {
            // What another save gave does not matter any more.
            rewards::forget_save();
            start::forget_save();
            self.reset_due = false;
            self.owed.clear();
        }
        let first = self.is_first_playthrough();
        if let Some((row, flags)) = self.current_mission().zip(self.flags.as_ref())
            && self.earned.update(row, flags)
        {
            log!(
                "REWARD: mission {row} won, rewards to give: {} of {} part(s)",
                self.earned.rewards,
                self.rewards.parts_per_mission
            );
            // Not when it is played again.
            if first && row == FIRST_MISSION && !is_cleared(flags) {
                start::first_visit();
            }
        }
    }

    /// Has the parts reset in the garage once the next playthrough has begun.
    fn poll_ending(&mut self) {
        let Some((row, playthrough)) = self.current_mission().zip(self.playthrough()) else {
            return;
        };
        let won = self.flags.as_ref().is_some_and(mission::won);
        let Some(new) = self.endings.update(row, playthrough, won, Instant::now()) else {
            return;
        };
        log!(
            "RESET: an ending was reached, playthrough {} begins, the parts are to be reset",
            new + 1
        );
        self.reset_soon();
    }

    /// Has the parts reset on the next visit to the garage.
    fn reset_soon(&mut self) {
        // The last mission's own rewards would not survive it.
        self.earned.rewards = 0;
        self.owed.clear();
        rewards::take_unshown();
        self.reset_due = true;
    }

    /// Follows the story's new start, and puts back the count of playthroughs. Runs often.
    fn poll_restart(&mut self) {
        self.poll_flow();
        if !death::running() {
            return;
        }
        if self.before.is_none() {
            self.note_before();
        }
        let Some(((row, count), game_data)) = self.current_mission().zip(self.playthrough()).zip(self.game_data_man())
        else {
            return;
        };
        let Some(old) = death::update(row, count) else {
            if !death::running() {
                self.before = None;
            }
            return;
        };
        let new = if self.wipe_progress { 0 } else { old };
        // SAFETY: the count that the game itself had there, or that of a new game.
        let written = unsafe { Process.write(game_data + PLAYTHROUGH, &new.to_le_bytes()) };
        match written {
            true => log!("DEATH: the story has begun again, playthrough count {old} -> {count} -> {new}"),
            false => log!("ERROR: the playthrough count stays at {count}"),
        }
        if self.wipe_progress {
            self.wipe();
        }
        self.garage = None;
        self.garage_menu = false;
        self.wait_for_menu = true;
        self.reset_soon();
    }

    /// Resets what the story's new start has left. The garage's state machine has not begun yet.
    fn wipe(&mut self) {
        let Some(manager) = self.event_flag_man() else {
            log!("ERROR: chests and progress stay, the flags were not found");
            return;
        };
        match self.tables().and_then(|t| wiped::chests(&Process, &t)) {
            Some(chests) => wipe::turn_off(manager, "chests with parts", &chests),
            None => log!("ERROR: chests stay as they are, their table was not found"),
        }
        wipe::turn_off(manager, "arena, Loghunt and endings", &wiped::progress());
        if let Some((records, game_data)) = self.records.zip(self.game_data_man()) {
            let clear = move || {
                // SAFETY: this is the game's thread. The player has just arrived in the garage with their save.
                for line in unsafe { records.clear(game_data) } {
                    log!("WIPE: {line}");
                }
            };
            // The windows of the loading screen are open by now.
            if popup::on_game_thread(Box::new(clear)).is_err() {
                log!("ERROR: arena, Loghunt and OS Tuning stay, the game's thread cannot be used");
            }
        }
        // These can all be earned again.
        rewards::forget_save();
        self.wiped = true;
    }

    fn note_before(&mut self) {
        // What changes now is of interest even if it did before.
        self.flag_muter.reset();
        self.word_muter.reset();
        self.flow_muter.reset();
        let flags = self
            .event_flag_man()
            .and_then(|m| Snapshot::read(&Process, m, self.max_flag));
        let inventory = self.game_data_man().and_then(|g| Inventory::read(&Process, g));
        let player = self.player_game_data().and_then(|p| Process.bytes(p, PLAYER_BYTES));
        if let Some(((flags, inventory), player)) = flags.zip(inventory).zip(player) {
            self.before = Some(Before {
                flags,
                inventory,
                player,
            });
        }
    }

    /// Logs what the new start has changed, before the parts are reset.
    fn log_kept(&mut self) {
        let Some(before) = self.before.take() else { return };
        let Some(after) = self
            .event_flag_man()
            .and_then(|m| Snapshot::read(&Process, m, self.max_flag))
        else {
            return;
        };
        let pick = |changes: &[(u32, bool)], on| changes.iter().filter(|c| c.1 == on).map(|c| c.0).collect::<Vec<_>>();
        let changes = after.changes_since(&before.flags);
        log!("KEPT: flags now off: {}", ranges(&pick(&changes, false)));
        log!("KEPT: flags now on: {}", ranges(&pick(&changes, true)));
        for (flag, on) in changes {
            if let Some(label) = flags::label(flag) {
                log!("  {flag} {}  <{label}>", if on { "ON" } else { "off" });
            }
        }
        if let Some(now) = self.game_data_man().and_then(|g| Inventory::read(&Process, g)) {
            let changes = now.changes_since(&before.inventory);
            log!("KEPT: {} items changed", changes.len());
            for (item, was, is) in changes {
                log!("  {item}: {was} -> {is}");
            }
        }
        if let Some(now) = self.player_game_data().and_then(|p| Process.bytes(p, PLAYER_BYTES)) {
            let (old, new) = (before.player.as_chunks::<4>().0, now.as_chunks::<4>().0);
            let changed: Vec<_> = (0..old.len()).filter(|i| old[*i] != new[*i]).collect();
            log!(
                "KEPT: {} of {} values of PlayerGameData changed",
                changed.len(),
                old.len()
            );
            for i in changed.into_iter().take(200) {
                let [old, new] = [old[i], new[i]].map(u32::from_le_bytes);
                log!("  PlayerGameData+{:#x}: {old} -> {new}", 4 * i);
            }
        }
    }

    /// Logs changes of the object that decides what follows a mission.
    fn poll_flow(&mut self) {
        const SIZE: usize = 0x200;
        let Some(now) = death::flow().and_then(|f| Process.bytes(f, SIZE)) else {
            return;
        };
        let old = std::mem::replace(&mut self.flow, now);
        let words = old.as_chunks::<4>().0.iter().zip(self.flow.as_chunks::<4>().0);
        for (i, (old, new)) in words.enumerate().filter(|(_, (old, new))| old != new) {
            let last = match self.flow_muter.check(i) {
                Verdict::Skip => continue,
                Verdict::Log => "",
                Verdict::LogLast => " (muted from now on)",
            };
            let [old, new] = [old, new].map(|w| u32::from_le_bytes(*w));
            log!("FLOW +{:#x}: {old} -> {new}{last}", 4 * i);
        }
    }

    /// Logs when the player's AC is destroyed, which is one way to lose.
    fn poll_health(&mut self) {
        const AP: u64 = 0x10;
        let fighting = self.current_mission().is_some_and(|row| row > 0 && row != GARAGE);
        let ap = self.player_game_data().and_then(|p| Process.i32(p + AP));
        let destroyed = fighting && ap == Some(0);
        if destroyed != self.destroyed {
            log!("PLAYER: AP is 0: {destroyed}, mission row {:?}", self.current_mission());
            self.destroyed = destroyed;
        }
    }

    /// Whether the weapons are still to be swapped after quitting between the first mission and the
    /// garage.
    fn missed_swap(&self, data: u64) -> bool {
        self.current_mission() == Some(GARAGE)
            && self.is_first_playthrough()
            && Inventory::read(&Process, data).is_some_and(|i| is_kit(&i))
    }

    /// Resets the parts of a new game or playthrough. Returns whether other parts have to wait for that.
    fn run_reset(&mut self) -> bool {
        let Some((award, game_data)) = self.award().zip(self.game_data_man()) else {
            return false;
        };
        if self.missed_swap(game_data) {
            start::first_visit();
        }
        if std::mem::take(&mut self.reset_due) && start::reset_parts() {
            log!("RESET: the parts go back to the starter kit");
        }
        let functions = self
            .function(EQUIP, EQUIP_AT)
            .zip(self.function(REMOVE_ITEM, REMOVE_ITEM_AT));
        let functions = functions.map(|(equip, remove)| StartFunctions { equip, remove });
        let reset = Reset {
            award,
            game_data,
            functions,
        };
        reset.step(popup::on_game_thread)
    }

    fn reset_parts(&mut self) {
        if !self.flags.as_ref().is_some_and(debug::in_garage) {
            log!("F4: ignored, only works in the garage");
        } else if start::reset_parts() {
            log!("F4: the parts go back to the starter kit");
        } else {
            log!("F4: ignored, a reset is running");
        }
    }

    /// One of the game's functions. `known` is where it is on 1.09.1, in case others look the same.
    fn function(&self, name: &str, known: u64) -> Option<u64> {
        self::known(&self.module, &self.found, name, known)
    }

    /// Hands out the parts for a mission won, if there is one to reward.
    fn give_reward(&mut self) {
        // Everything else waits until the story has begun anew.
        if death::running() || self.run_reset() {
            return;
        }
        for part in rewards::take_unshown() {
            log!("CHEST: the results screen did not show {part}");
            popup::announce(part);
        }
        let Some((award, data)) = self.award().zip(self.game_data_man()) else {
            return;
        };
        let needle = self.needle_due(data);
        if (self.earned.rewards == 0 && self.owed.is_empty() && !needle) || Inventory::read(&Process, data).is_none() {
            return;
        }
        let mut gifts = rewards::parts_for(&self.rewards, &std::mem::take(&mut self.owed));
        if self.earned.rewards > 0 {
            self.earned.rewards -= 1;
            // VE-60SNA takes the place of the first part.
            let parts = self.rewards.parts_per_mission;
            gifts.push(("REWARD", parts.saturating_sub(u32::from(needle))));
        }
        let odds = self.rewards.odds;
        let give = move || {
            if let Some(inventory) = Inventory::read(&Process, data).filter(|_| needle)
                && let Some(part) = pool::draw_needle(|p| inventory.items.contains_key(&p), debug::random())
            {
                award.give_part("REWARD before the Ice Worm", part);
            }
            for (why, parts) in gifts {
                match Inventory::read(&Process, data) {
                    Some(inventory) => award.give_random(why, &inventory, &odds, parts),
                    None => log!("ERROR: a {why} was lost, the inventory cannot be read"),
                }
            }
        };
        if let Err(give) = popup::on_game_thread(Box::new(give)) {
            give();
        }
    }

    /// Whether the player needs VE-60SNA for the next mission and has none. Reads the flags anew, as the garage may
    /// have turned one on just before its menu opened.
    fn needle_due(&self, data: u64) -> bool {
        let is_on = |flag| {
            let place = self.event_flag_man().and_then(|m| flags::locate(&Process, m, flag));
            place.is_some_and(|(at, mask)| Process.u8(at).is_some_and(|b| b & mask != 0))
        };
        pool::needle_due(is_on)
            && Inventory::read(&Process, data)
                .is_some_and(|i| pool::draw_needle(|p| i.items.contains_key(&p), 0).is_some())
    }

    /// Saves the scripts of each mission once it has had time to load.
    fn poll_mission(&mut self) {
        let Some(now) = self.current_mission() else {
            return;
        };
        if self.mission != Some(now) {
            let before = self.mission.replace(now);
            self.wiped &= now == GARAGE;
            let results = ARENA_RESULTS_OPENED.swap(false, Relaxed);
            if let Some(fight) = before.filter(|row| ARENA.contains(row)) {
                log!("ARENA: fight {fight} ended, now in row {now}, its results were shown: {results}");
            }
            check_hooks(&self.module, &format!("when row {now} began"));
            // The tables are gone at the title screen.
            if now >= 0 {
                self.lock_menus();
            }
            self.scripts_due = (now > 0).then(|| Instant::now() + SCRIPT_DELAY);
            if now == FIRST_MISSION {
                self.check_start();
            }
        }
        if self.scripts_due.take_if(|due| Instant::now() >= *due).is_some() {
            self.save_scripts(&now.to_string());
            self.save_machines();
        }
    }

    /// Keeps the menus locked that the player must not have, unless the settings say otherwise.
    fn lock_menus(&self) {
        let Some(tables) = self.tables().filter(|_| self.lock_menus) else {
            return;
        };
        let locked = menus::locks(&Process, &tables).and_then(|changes| start::apply("MENUS", &changes));
        match locked {
            Ok(0) => {}
            Ok(changed) => log!("MENUS: the shop, training and mission replay are locked, {changed} rows changed"),
            Err(e) => log!("ERROR: the menus are not locked, {e}"),
        }
        let flags = self.flags.as_ref();
        if flags.is_some_and(|f| f.is_set(menus::NEVER)) {
            log!("ERROR: the locked menus are open, flag {} is on", menus::NEVER);
        }
    }

    /// Tells whether the first mission is played with the right AC.
    fn check_start(&self) {
        let inventory = self.game_data_man().and_then(|g| Inventory::read(&Process, g));
        match inventory.map(|i| has_frame(&i)) {
            Some(true) => log!("START: the player has the JAILBREAK frame"),
            Some(false) => log!("ERROR: the first mission began without the JAILBREAK frame"),
            None => log!("START: the inventory cannot be read yet"),
        }
    }

    /// Searches on another thread, because it takes seconds. Does nothing if one is running.
    fn save_scripts(&self, reason: &str) {
        let Some(saver) = self.scripts.clone() else { return };
        let reason = reason.to_owned();
        std::thread::spawn(move || {
            if let Ok(mut saver) = saver.try_lock() {
                saver.run(&reason);
            }
        });
    }

    /// Saves the state machines that are loaded, if their repository is there.
    fn save_machines(&mut self) {
        if let Some(repository) = self.instance(&["EsdRepository"], None)
            && let Some(machines) = &mut self.machines
        {
            machines.run(repository);
        }
    }

    fn award(&self) -> Option<Award> {
        [ANNOUNCE_ITEM, ADD_ITEM]
            .iter()
            .find_map(|name| self.found.get(name).and_then(Found::unique))
            .filter(|f| self.module.is_code(*f))
            .map(Award)
    }

    fn award_part(&mut self) {
        let flags = self
            .event_flag_man()
            .and_then(|m| Snapshot::read(&Process, m, self.max_flag));
        let inventory = self.game_data_man().and_then(|g| Inventory::read(&Process, g));
        match (self.award(), flags, inventory) {
            (Some(award), Some(flags), Some(inventory)) => award.give(&flags, &inventory, &self.rewards.odds),
            _ => log!("F1: ignored, the game is not ready or its add-item function was not found"),
        }
    }

    fn win_mission(&mut self) {
        let manager = self.event_flag_man();
        let flags = manager.and_then(|m| Snapshot::read(&Process, m, self.max_flag));
        match manager.zip(flags) {
            Some((manager, flags)) => self.winner.win(manager, &flags),
            None => log!("F2: ignored, the game is not ready"),
        }
    }

    fn toggle_weak_enemies(&mut self) {
        let rows = self.tables().and_then(|t| t.rows(&Process, "NpcParam"));
        let set_health = self.found.get(SET_HEALTH).and_then(Found::unique);
        let set_health = set_health.filter(|f| self.module.is_code(*f));
        let characters = self.singletons.get("WorldChrMan").copied();
        match rows {
            Some(rows) => self.weak.toggle(&rows, set_health.zip(characters)),
            None => log!("F3: ignored, the enemy table is not loaded"),
        }
    }

    fn tables(&self) -> Option<Tables> {
        Tables::read(
            &Process,
            self.instance(&["CSRegulationManager", "SoloParamRepository"], None)?,
        )
    }

    fn poll_singletons(&mut self) {
        if Instant::now() < self.next_singletons {
            return;
        }
        self.next_singletons = Instant::now() + SINGLETON_INTERVAL;
        let now = locate::singletons();
        if now.len() == self.singletons.len() {
            return;
        }
        let slots = ["CSEventState", "CSMissionMan"].map(|name| now.get(name).copied());
        if slots[0].is_some()
            && let Some((handler, story, code)) = self.code_to_save.take()
        {
            let module = self.module.clone();
            std::thread::spawn(move || save_menu_code(module, handler, story, slots, &code));
        }
        log!("--- singletons: {} known", now.len());
        for (name, slot) in now.iter().filter(|(n, _)| !self.singletons.contains_key(*n)) {
            log!("  {name} at +{:#x}", self.module.rva(*slot));
        }
        for (name, site) in [("CSEventFlagMan", EVENT_FLAG_MAN), ("GameDataMan", GAME_DATA_MAN)] {
            let pattern = self.found.get(site).map(|f| &f.targets[..]).unwrap_or_default();
            let agrees = now.get(name).map(|slot| pattern.contains(slot));
            log!("{name}: singleton and pattern agree: {agrees:?}");
        }
        self.singletons = now;
    }

    fn poll_flags(&mut self) {
        let Some(now) = self
            .event_flag_man()
            .and_then(|m| Snapshot::read(&Process, m, self.max_flag))
        else {
            return;
        };
        match &self.flags {
            None => log_flags(&now),
            Some(old) => {
                let changes = now.changes_since(old);
                if changes.len() > BULK_FLAGS {
                    let pick = |on| changes.iter().filter(|c| c.1 == on).map(|c| c.0).collect::<Vec<_>>();
                    log!("FLAGS {} changed at once (save loaded or reset?)", changes.len());
                    log!("  now on:  {}", ranges(&pick(true)));
                    log!("  now off: {}", ranges(&pick(false)));
                } else {
                    for (flag, on) in changes {
                        let last = match self.flag_muter.check(flag) {
                            Verdict::Skip => continue,
                            Verdict::Log => "",
                            Verdict::LogLast => " (muted from now on)",
                        };
                        let label = flags::label(flag).map(|l| format!("  <{l}>")).unwrap_or_default();
                        log!("FLAG {flag} {}{label}{last}", if on { "ON" } else { "off" });
                    }
                }
            }
        }
        if let Some(manager) = self.event_flag_man() {
            let machines = self.instance(&["EsdRepository"], None);
            self.winner.step(manager, &now, machines);
        }
        if mission::results(&now) && !self.flags.as_ref().is_some_and(mission::results) {
            rewards::take_unshown();
        }
        if let Some(old) = &self.flags {
            let owed = rewards::without_results(old, &now);
            // If the game still knows what was reached before a wipe, it turns these flags on again.
            match self.wiped && !owed.is_empty() {
                true => log!(
                    "WIPE: {} reward(s) came back with their flags, they are not given",
                    owed.len()
                ),
                false => self.owed.extend(owed),
            }
            if self.is_first_playthrough() && first_visit(old, &now) {
                start::first_visit();
            }
        }
        self.flags = Some(now);
    }

    /// The garage's menu has just opened.
    fn enter_garage(&mut self) {
        self.garage = Some(Instant::now());
        self.garage_menu = true;
        self.wait_for_menu = false;
        popup::allow(true);
        // If the player should have got here by a new start and did not, one from here may still work.
        let retry = || {
            death::retry();
        };
        if death::running() && popup::on_game_thread(Box::new(retry)).is_err() {
            log!("ERROR: the story stays, the game's thread cannot be used");
        }
        self.log_kept();
        self.give_reward();
        check_hooks(&self.module, "in the garage");
    }

    /// Lets popups open while the player is in the garage.
    fn poll_garage(&mut self) {
        /// The flag for the garage can come on this long after its menu opens.
        const LAG: Duration = Duration::from_secs(2);
        /// If the menu was not recognised, wait this long for it.
        const SETTLE: Duration = Duration::from_secs(3);
        const OVERDUE: Duration = Duration::from_secs(10);
        let stay = |garage: Option<Instant>| garage.map(|since| since.elapsed()).unwrap_or_default();
        let here = self.flags.as_ref().is_some_and(debug::in_garage);
        if here && self.garage.is_none() {
            self.garage = Some(Instant::now());
            check_hooks(&self.module, "in the garage");
        } else if !here && !(self.garage_menu && stay(self.garage) < LAG) {
            self.garage = None;
            self.garage_menu = false;
        }
        let stay = stay(self.garage);
        let ready = self.garage_menu || (stay > SETTLE && !self.wait_for_menu);
        popup::allow(ready);
        if ready {
            self.give_reward();
        }
        let (waiting, frames) = popup::waiting();
        let overdue = waiting > 0 && stay > OVERDUE;
        if overdue && !self.popup_overdue {
            log!("popup: {waiting} waiting for an open window, {frames} window frames so far");
        }
        self.popup_overdue = overdue;
    }

    fn poll_inventory(&mut self) {
        let Some(now) = self.game_data_man().and_then(|g| Inventory::read(&Process, g)) else {
            return;
        };
        match &self.inventory {
            None => log_inventory(&now),
            Some(old) => {
                for (item, was, is) in now.changes_since(old) {
                    log!("INVENTORY {item}: {was} -> {is}");
                }
            }
        }
        self.inventory = Some(now);
    }

    /// Watches the start of the player's data to find counters such as the playthrough number.
    fn poll_words(&mut self) {
        let game_data = self.game_data_man();
        let mut regions = vec![("GameDataMan", game_data), ("PlayerGameData", self.player_game_data())];
        let popups = self.instance(&["MapItemMan"], None).map(|m| m + grants::POPUPS);
        regions.push(("PartsToShow", popups));
        regions.extend(STATE_SINGLETONS.map(|name| (name, self.instance(&[name], None))));
        for (region, base) in regions {
            let size = match region {
                "CSMissionMan" => MISSION_MAN_BYTES,
                "PartsToShow" => POPUP_BYTES,
                _ => WATCHED_BYTES,
            };
            let Some(now) = base.and_then(|b| Process.bytes(b, size)) else {
                continue;
            };
            let word = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
            if let Some(old) = self.words.get(region) {
                let changed: Vec<_> = (0..size)
                    .step_by(4)
                    .filter(|&i| word(old, i) != word(&now, i) && !NOISE.contains(&(region, i)))
                    .collect();
                if changed.len() > BULK_WORDS {
                    log!("DATA {region}: {} values changed at once", changed.len());
                } else {
                    for i in changed {
                        let last = match self.word_muter.check((region, i)) {
                            Verdict::Skip => continue,
                            Verdict::Log => "",
                            Verdict::LogLast => " (muted from now on)",
                        };
                        log!("DATA {region}+{i:#x}: {} -> {}{last}", word(old, i), word(&now, i));
                    }
                }
            }
            self.words.insert(region, now);
        }
    }

    fn log_state(&self) {
        match &self.flags {
            Some(f) => log_flags(f),
            None => log!("flags: not available yet"),
        }
        match &self.inventory {
            Some(i) => log_inventory(i),
            None => log!("inventory: not available yet"),
        }
        for (region, bytes) in &self.words {
            log!("{region}, non-zero values:");
            for (i, w) in bytes
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .filter(|(_, w)| **w != [0; 4])
            {
                log!("  +{:#x} = {}", i * 4, u32::from_le_bytes(*w));
            }
        }
    }

    /// Logs the rows the mod will rely on, once the game has loaded its tables.
    fn log_params(&self) -> Option<()> {
        let tables = self.tables()?;
        let rows = |name: &str| {
            let rows = tables.rows(&Process, name);
            if rows.is_none() {
                log!("  {name}: missing");
            }
            rows.unwrap_or_default()
        };
        log!("--- params: {} tables", tables.len());
        for name in ["UnlockParam_MenuCommand", "UnlockParam_DLC"] {
            for (id, at) in rows(name) {
                if let Some(u) = Unlock::read(&Process, at) {
                    log!("  {name} {id}: type {} ref {}", u.kind, u.reference);
                }
            }
        }
        match Sources::conditions(&Process, &tables) {
            Some(conditions) => {
                for (part, u) in &conditions {
                    log!("  reward {}: type {} ref {}", part_name(*part), u.kind, u.reference);
                }
                let sources = Sources::new(&conditions);
                for (reward, part) in sources.list() {
                    log!("  {reward}: {}", part_name(part));
                }
                rewards::set_sources(sources);
            }
            None => log!("ERROR: the conditions for Loghunt and arena rewards were not found, they may come twice"),
        }
        match wiped::chests(&Process, &tables) {
            Some(chests) => log!("  {} flags of chests with parts: {}", chests.len(), ranges(&chests)),
            None => log!("ERROR: the flags of chests were not found"),
        }
        for (id, at) in rows("CharaInitParam") {
            // Starter AC, and the row that lists the C3 frame.
            if id == 30_000_020 || id == 9988 {
                for (slot, offset, category) in params::LOADOUT {
                    let part = Process.i32(at + offset).filter(|v| *v > 0);
                    if let Some(p) = part {
                        log!(
                            "  CharaInitParam {id} {slot}: {}",
                            ItemId::from_lot(*category, p as u32)
                        );
                    }
                }
            }
        }
        for (id, at) in rows("ItemLotParam") {
            if let Some(part) = params::lot_part(&Process, at) {
                log!("  ItemLotParam {id}: {part}");
            }
        }
        Some(())
    }
}

/// Number and name of a part of any kind.
fn part_name(row: u32) -> String {
    let id = |category| ItemId::from_lot(category, row);
    let name = [0, 1, 5, 6, 7].into_iter().find_map(|c| catalogue::name(id(c)));
    format!("{row} \"{}\"", name.unwrap_or("?"))
}

fn log_flags(s: &Snapshot) {
    let on = s.set_flags();
    log!(
        "flags: {} groups of {}, {} on: {}",
        s.group_count(),
        s.flags_per_group(),
        on.len(),
        ranges(&on)
    );
    for flag in on {
        if let Some(l) = flags::label(flag) {
            log!("  {flag} on  <{l}>");
        }
    }
}

fn log_inventory(inv: &Inventory) {
    log!(
        "inventory: {} entries, slots {}, {} distinct items",
        inv.count,
        inv.slots,
        inv.items.len()
    );
    for (item, n) in &inv.items {
        log!("  {item} x{n}");
    }
}
