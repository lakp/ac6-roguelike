//! Finds what the rules need in the game, and replaces the functions that go against them. All of this happens
//! once, before the player can start a game.

use crate::diagnostics::Recorder;
use crate::game::{Game, current_row};
use crate::rewards::Giver;
use crate::{death, detail, log, photo, start};
use ac6rl_core::config::{Config, Rewards};
use ac6rl_core::memory::Memory;
use ac6rl_core::pause::{ARENA, Gate, Opening, PauseButton};
use ac6rl_core::photo::{Flags as PhotoFlags, START_BYTES};
use ac6rl_core::pool;
use ac6rl_game::arena;
use ac6rl_game::commands;
use ac6rl_game::game_thread::{self, Window};
use ac6rl_game::grants;
use ac6rl_game::locate::{
    self, ANNOUNCE_ITEM, CLEAR_PROGRESS, DLC_PARTS, EMPTY_CHEST, EVENT_FLAG_MAN, Found, GIVE_FIXED, GIVE_LOGHUNT,
    GROW_LIST, LOGHUNT_GROW, LOGHUNT_STATE, MISSION_MENU, OPPONENT_LOOK, RESET_PLAYER, REWARD_POPUP, RUN_WINDOW,
    SELECTED_OPPONENT, SHOW_OPPONENT, START_PHOTO,
};
use ac6rl_game::loghunt::Functions;
use ac6rl_game::module::{GameModule, game_version};
use ac6rl_game::popup;
use ac6rl_game::process::Process;
use ac6rl_game::protection;
use ac6rl_game::records::Records;
use ac6rl_game::replay;
use ac6rl_game::story::{self, Story};
use ac6rl_game::trace;
use ac6rl_game::window;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Version of the game's executable that the mod was made for and tested with: App Ver. 90.
const TESTED: &str = "1.9.0.0";
/// The window with the garage's menu. It opens when the player can start to use it.
const GARAGE_MENU: &str = "01_GarageTopMenu";
/// The window with the menu that pauses a mission, and the failure menu.
const MAIN_MENU: &str = "01_MainMenu";
/// The one with the results of a mission. It adds the COAM earned.
const RESULTS: &str = "02_MissionResult";
/// Set when the garage's window opens.
static GARAGE_MENU_OPENED: AtomicBool = AtomicBool::new(false);

/// Whether the garage's menu has opened since the last call.
pub fn garage_menu_opened() -> bool {
    GARAGE_MENU_OPENED.swap(false, Relaxed)
}

/// What the rules work with.
pub struct Setup {
    pub game: Game,
    pub giver: Option<Giver>,
    /// What a full wipe clears, if a death is to be one.
    pub records: Option<Records>,
}

/// `None` if this is no game.
pub fn run(config: &Config, recorder: &mut Recorder) -> Option<Setup> {
    /// How long to wait for the game's window, and then until the game has set itself up.
    const WINDOW: Duration = Duration::from_secs(120);
    const DELAY: Duration = Duration::from_secs(5);
    let version = game_version();
    let version = version.as_deref().unwrap_or("unknown");
    log!("game executable version: {version}");
    if version != TESTED {
        log!(
            "WARNING: this version of the game was not tested, only {TESTED}. What is not found with certainty stays off"
        );
    }
    let Some(module) = GameModule::current() else {
        log!("ERROR: could not read the game's executable header");
        return None;
    };
    detail!("module size {:#x}, {} code section(s)", module.size, module.code.len());

    let start = Instant::now();
    while !window::exists() && start.elapsed() < WINDOW {
        std::thread::sleep(Duration::from_millis(250));
    }
    let reset = replace_start(&module, recorder, DELAY);

    let started = Instant::now();
    let mut found = locate::scan(&module);
    // Its first bytes are different now.
    found.insert(RESET_PLAYER, reset);
    detail!("--- functions (scan took {} ms)", started.elapsed().as_millis());
    let game = Game::new(module, found);
    recorder.before_hooks(&game);

    let checks = protection::checks(&game.module);
    detail!("copy protection: {checks:?}");
    if checks.active() {
        log!("WARNING: copy protection is active. Set disable_arxan = true in the .me3 file");
    }
    hide_dlc_parts(&game);
    let handler = block_fixed_parts(&game, recorder);
    let story = handler.and_then(|h| prepare_deaths(&game, h));
    recorder.deaths(handler, story);
    let giver = find_giver(&game, config.rewards);
    if let Some(giver) = giver {
        replace_rewards(&game, giver);
    }
    follow_windows(&game, recorder);
    if config.unlock_all {
        open_arena_list(&game);
        open_replay_list(&game);
    }
    prepare_popups(&game);
    recorder.install(&game);
    match handler {
        Some(handler) => {
            if config.pause_button == PauseButton::PhotoMode {
                prepare_photo(&game.found);
            }
            guard_menus(&game.module, handler, recorder, config.pause_button);
        }
        None => log!("ERROR: the pause menu opens as usual, and so does the arena's failure menu"),
    }
    let records = config.wipe_ng_plus_progress.then(|| find_records(&game)).flatten();
    Some(Setup { game, giver, records })
}

/// Makes new games start with the kit. The game gets its start ready before the title screen, a few
/// seconds after its window opens, so this cannot wait for the rest. Takes as long as `delay`.
fn replace_start(module: &GameModule, recorder: &mut Recorder, delay: Duration) -> Found {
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
            recorder.before_start(module, function);
            // SAFETY: the pattern identified exactly one place, inside the game's code.
            match unsafe { start::replace_start(function) } {
                Ok(()) => detail!("{RESET_PLAYER} hook: installed"),
                Err(e) => log!("ERROR: {RESET_PLAYER} hook: failed, {e}"),
            }
        }
        None => log!("ERROR: a new game starts as in the unmodded game, {RESET_PLAYER} was not found with certainty"),
    }
    std::thread::sleep(left());
    found
}

/// Keeps the game from giving the parts of DLCs in the garage.
fn hide_dlc_parts(game: &Game) {
    let Some(function) = game.function(DLC_PARTS) else {
        log!("ERROR: the parts of DLCs are not blocked, {DLC_PARTS} was not found with certainty");
        return;
    };
    // SAFETY: the pattern identified exactly one place, inside the game's code.
    match unsafe { grants::hide_dlc_parts(function) } {
        Ok(()) => detail!("{DLC_PARTS} hook: installed"),
        Err(e) => log!("ERROR: {DLC_PARTS} hook: failed, the parts of DLCs are not blocked, {e}"),
    }
}

/// Stops the game from giving parts at fixed points in the story. Returns the function that handles
/// the state machines' commands, if those are filtered now.
fn block_fixed_parts(game: &Game, recorder: &Recorder) -> Option<u64> {
    let module = &game.module;
    let Some(function) = game.function(GIVE_FIXED) else {
        log!("ERROR: fixed parts are not blocked, {GIVE_FIXED} was not found with certainty");
        return None;
    };
    let allow = |item| {
        let allowed = pool::may_be_fixed(item);
        match allowed {
            true => detail!("FIXED {item}: allowed"),
            false => log!("FIXED {item}: BLOCKED"),
        }
        allowed
    };
    let record = recorder.commands();
    let observer = move |number, values: &dyn Fn() -> Vec<Option<i32>>| {
        record(number, values);
        death::check_command(number, values, current_row)
    };
    // This changes no code, so the game cannot undo it.
    // SAFETY: the pattern identified exactly one place, inside the game's code.
    let filtered = unsafe { commands::filter_items(module, function, Box::new(allow), Box::new(observer)) };
    match &filtered {
        Ok(at) => {
            detail!(
                "fixed parts are blocked, in the table at +{:#x} for +{:#x}",
                module.rva(at.entry),
                module.rva(at.handler)
            );
            let others: Vec<_> = at.others.iter().map(|f| format!("+{:#x}", module.rva(*f))).collect();
            if !others.is_empty() {
                detail!("{GIVE_FIXED} has other callers too: {}", others.join(", "));
            }
            return Some(at.handler);
        }
        Err(e) => log!("ERROR: fixed parts: the command could not be filtered, {e}"),
    }
    None
}

/// Finds what clears the arena record and the Loghunt.
fn find_records(game: &Game) -> Option<Records> {
    let module = &game.module;
    let clear_all = game.function(CLEAR_PROGRESS);
    let records = clear_all.ok_or(format!("{CLEAR_PROGRESS} was not found with certainty"));
    match records.and_then(|f| Records::find(module, f)) {
        Ok(records) => {
            let at = records.functions().map(|f| format!("+{:#x}", module.rva(f)));
            detail!("a full wipe clears arena and Loghunt with {}", at.join(" "));
            Some(records)
        }
        Err(e) => {
            log!("ERROR: a death is no full wipe, only the parts are reset, {e}");
            None
        }
    }
}

/// Finds what ends a run. `handler` is the function that handles the state machines' commands.
fn prepare_deaths(game: &Game, handler: u64) -> Option<Story> {
    let story = Story::find(&game.module, handler);
    let player = game.player_data();
    match story.and_then(|s| Ok((s, player.ok_or("the player's data was not found")?))) {
        Ok((story, player)) => {
            detail!(
                "deaths: a lost mission starts the story anew, with +{:#x}",
                game.module.rva(story.restart)
            );
            death::prepare(story, player);
            Some(story)
        }
        Err(e) => {
            log!("ERROR: deaths: the failure menu stays, {e}");
            None
        }
    }
}

/// Finds what opens photo mode, which takes the place of the pause menu.
fn prepare_photo(found: &BTreeMap<&str, Found>) {
    let code = found.get(START_PHOTO).and_then(Found::unique);
    let flags = code.and_then(|at| PhotoFlags::read(&Process.bytes(at, START_BYTES)?));
    match flags {
        Some(flags) => {
            detail!("photo mode: opens instead of the pause menu, with {flags:x?}");
            photo::prepare(flags);
        }
        None => log!("ERROR: photo mode does not open instead of the pause menu, its flag was not found"),
    }
}

/// Keeps the pause menu from opening, if that is wanted, and the results after a death. Starts the story anew when
/// an arena fight is lost, instead of showing the failure menu. No command opens that one in the arena.
fn guard_menus(module: &GameModule, handler: u64, recorder: &Recorder, button: PauseButton) {
    let Some(&function) = story::results_and_menu(module, handler).get(1) else {
        log!("ERROR: the pause menu opens as usual, the failure menu's function was not found");
        return;
    };
    let gate = Arc::new(Mutex::new(Gate::new(button)));
    let record = recorder.failure_menu(module);
    let asked = Arc::clone(&gate);
    let observer = move |values: [u64; 4], callers| {
        let row = current_row();
        record(values, callers, row);
        // In missions, the command was replaced already if it can be.
        let fight = row.filter(|row| ARENA.contains(row) && values[1] as i32 == 1);
        let hidden = fight.is_some_and(|row| death::begin(&format!("arena fight {row} was lost")));
        let mut gate = asked.lock().unwrap_or_else(PoisonError::into_inner);
        gate.failure_menu(row, hidden, Instant::now());
    };
    // SAFETY: the code for commands calls it with four whole numbers.
    match unsafe { trace::observe::<0>(function, Box::new(observer)) } {
        Ok(()) => detail!("failure menu hook: installed at +{:#x}", module.rva(function)),
        // Without it, the two menus cannot be told apart.
        Err(e) => return log!("ERROR: the pause menu opens as usual, the failure menu hook failed, {e}"),
    }
    let record = recorder.menus(module);
    game_thread::guard(move |step| {
        let name = window_name(step);
        if name == RESULTS && death::hides_results() {
            detail!("MENU {RESULTS} stays closed, mission row {:?}", current_row());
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
        record(step, row, opening);
        // Nothing is to hold up the way to the garage.
        if opening == Opening::Photo && !death::running() {
            photo::open();
        }
        opening
    });
}

/// Finds what giving parts takes.
fn find_giver(game: &Game, rewards: Rewards) -> Option<Giver> {
    let Some((add_item, player)) = game.function(ANNOUNCE_ITEM).zip(game.player_data()) else {
        log!(
            "ERROR: no parts are given or reset, and chests and Loghunt are unchanged: what giving parts takes was not \
             found with certainty"
        );
        return None;
    };
    Some(Giver {
        add_item,
        player,
        rewards,
    })
}

/// Makes chests and Loghunt give random parts.
fn replace_rewards(game: &Game, giver: Giver) {
    let chests = || {
        // SAFETY: the pattern identified exactly one place, inside the game's code.
        unsafe { giver.replace_chests(needed(game, EMPTY_CHEST)?) }
    };
    let loghunt = || {
        let functions = Functions {
            give_all: needed(game, GIVE_LOGHUNT)?,
            state: needed(game, LOGHUNT_STATE)?,
            grow: needed(game, LOGHUNT_GROW)?,
        };
        let flags = game.found.get(EVENT_FLAG_MAN).and_then(Found::unique);
        let flags = flags.ok_or("the event flags were not found with certainty")?;
        // SAFETY: as above.
        unsafe { giver.replace_loghunt(functions, flags) }
    };
    for (name, result) in [(EMPTY_CHEST, chests()), (GIVE_LOGHUNT, loghunt())] {
        match result {
            Ok(()) => detail!("{name} hook: installed, its parts are replaced"),
            Err(e) => log!("ERROR: {name} hook: failed, {e}"),
        }
    }
}

/// Lets the player fight the arena's opponents in any order.
fn open_arena_list(game: &Game) {
    let open = || {
        let functions = arena::Functions {
            show: needed(game, SHOW_OPPONENT)?,
            selected: needed(game, SELECTED_OPPONENT)?,
            look: needed(game, OPPONENT_LOOK)?,
        };
        // SAFETY: each pattern identified exactly one place, inside the game's code.
        unsafe { arena::open_list(functions) }
    };
    match open() {
        Ok(()) => detail!("{SHOW_OPPONENT} hook: installed, opponents can be fought in any order"),
        Err(e) => log!("ERROR: the arena's opponents still have to be beaten in order, {e}"),
    }
}

/// Lets the player replay any mission, once the rules know them all.
fn open_replay_list(game: &Game) {
    /// Where the function is on 1.09.1, in case others look the same.
    const MISSION_MENU_AT: u64 = 0x102_8B10;
    let open = || {
        let menu = game.known(MISSION_MENU, MISSION_MENU_AT);
        let menu = menu.ok_or(format!("{MISSION_MENU} was not found with certainty"))?;
        let grow = needed(game, GROW_LIST)?;
        // SAFETY: each pattern identified exactly one place, inside the game's code.
        unsafe { replay::open_list(menu, grow) }
    };
    match open() {
        Ok(()) => detail!("{MISSION_MENU} hook: installed, every mission can be replayed"),
        Err(e) => log!("ERROR: only missions that were cleared can be replayed, {e}"),
    }
}

/// One of the game's functions, or why it cannot be used.
fn needed(game: &Game, name: &str) -> Result<u64, String> {
    game.function(name)
        .ok_or(format!("{name} was not found with certainty"))
}

/// Follows the windows that open. Nearly everything that the rules do on the game's thread depends on that.
fn follow_windows(game: &Game, recorder: &Recorder) {
    /// Where the function is on 1.09.1, in case others look the same.
    const RUN_WINDOW_AT: u64 = 0xD6_1AF0;
    const WITHOUT: &str = "missions earn no parts, parts are not reset, and the pause menu opens as usual";
    let Some(run) = game.known(RUN_WINDOW, RUN_WINDOW_AT) else {
        log!("ERROR: {WITHOUT}: {RUN_WINDOW} was not found with certainty");
        return;
    };
    let record = recorder.windows(&game.module);
    let opened = move |Window { step, window, parent }| {
        let name = window_name(step);
        if name == GARAGE_MENU {
            GARAGE_MENU_OPENED.store(true, Relaxed);
        }
        record(&name, step, window, parent);
    };
    // SAFETY: the pattern identified one place, inside the game's code.
    match unsafe { game_thread::install(run, opened) } {
        Ok(()) => detail!("{RUN_WINDOW} hook: installed"),
        Err(e) => log!("ERROR: {WITHOUT}: {RUN_WINDOW} hook: failed, {e}"),
    }
}

/// Finds what shows new parts to the player.
fn prepare_popups(game: &Game) {
    let Some(create) = game.function(REWARD_POPUP) else {
        log!("ERROR: popup: not available, {REWARD_POPUP} was not found with certainty");
        return;
    };
    let module = game.module.clone();
    let observer = move |event| match event {
        popup::Event::Opened { item, parent } => {
            detail!("POPUP opened for {item} in {parent:x}, a {:?}", module.class_of(parent));
        }
        popup::Event::Closed { status } => detail!("POPUP closed, status {status:#x}"),
        popup::Event::Refused { item } => log!("POPUP refused by the game for {item}"),
        popup::Event::Lost => log!("POPUP lost, its parent has no windows left"),
    };
    // SAFETY: the pattern identified exactly one place, inside the game's code.
    unsafe { popup::install(create, observer) };
    detail!("popup: ready");
}

/// Name of the file with the graphics of a step's window.
fn window_name(step: u64) -> String {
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
