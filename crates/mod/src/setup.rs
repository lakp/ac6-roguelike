//! Finds what the rules need in the game, and replaces the functions that go against them. All of this happens
//! once, before the player can start a game.

use crate::death::Deaths;
use crate::diagnostics::Recorder;
use crate::game::{Game, current_mission};
use crate::photo::Photo;
use crate::rewards::{Giver, SharedLedger};
use crate::{detail, log, start};
use ac6rl_core::config::{Config, Rewards};
use ac6rl_core::memory::Memory;
use ac6rl_core::mission::Place;
use ac6rl_core::pause::{Gate, Opening, PauseButton};
use ac6rl_core::photo::{Flags as PhotoFlags, START_BYTES};
use ac6rl_core::pool;
use ac6rl_core::sync::lock;
use ac6rl_game::arena;
use ac6rl_game::commands;
use ac6rl_game::game_thread::{self, Window};
use ac6rl_game::grants;
use ac6rl_game::locate::{
    self, ANNOUNCE_ITEM, CLEAR_PROGRESS, DLC_PARTS, EMPTY_CHEST, Found, GIVE_FIXED, GIVE_LOGHUNT, GROW_LIST,
    LOGHUNT_GROW, LOGHUNT_STATE, MISSION_MENU, OPPONENT_LOOK, RESET_PLAYER, REWARD_POPUP, RUN_WINDOW,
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
use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Version of the game's executable that the mod was made for and tested with: App Ver. 90.
const TESTED: &str = "1.9.0.0";
/// The window with the garage's menu. It opens when the player can start to use it.
const GARAGE_MENU: &str = "01_GarageTopMenu";
/// The window with the menu that pauses a mission, and the failure menu.
const MAIN_MENU: &str = "01_MainMenu";
/// The one with the results of a mission. It adds the COAM earned.
const RESULTS: &str = "02_MissionResult";

/// What the rules work with.
pub struct Setup {
    pub game: Game,
    pub giver: Option<Giver>,
    pub ledger: SharedLedger,
    pub deaths: Arc<Deaths>,
    /// Set each time the garage's menu opens.
    pub garage_menu_opened: Arc<AtomicBool>,
    /// What a full wipe clears, if a death is to be one.
    pub records: Option<Records>,
}

/// Logs how it went: what was `done`, for developers, or how the game plays `without` it, and why.
fn report<T>(done: impl Display, without: &str, result: Result<T, String>) -> Option<T> {
    match result {
        Ok(found) => {
            detail!("{done}");
            Some(found)
        }
        Err(e) => {
            log!("ERROR: {without}, {e}");
            None
        }
    }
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
    // The game gets its start ready before the title screen, a few seconds after its window opens, so this cannot wait
    // for the rest.
    let start = Instant::now();
    let reset = find_reset(&module, DELAY);
    report(
        format_args!("{RESET_PLAYER} hook: installed"),
        "a new game starts as in the unmodded game",
        replace_start(&module, &reset, recorder),
    );
    std::thread::sleep(DELAY.saturating_sub(start.elapsed()));

    let started = Instant::now();
    let mut found = locate::scan(&module);
    // Its first bytes are different now.
    found.insert(RESET_PLAYER, reset);
    detail!("--- functions (scan took {} ms)", started.elapsed().as_millis());
    let game = Game { module, found };
    recorder.before_hooks(&game);

    let checks = protection::checks(&game.module);
    detail!("copy protection: {checks:?}");
    if checks.active() {
        log!("WARNING: copy protection is active. Set disable_arxan = true in the .me3 file");
    }
    report(
        format_args!("{DLC_PARTS} hook: installed"),
        "the parts of DLCs are not blocked",
        hide_dlc_parts(&game),
    );
    let deaths = Arc::new(Deaths::default());
    let handler = report(
        "fixed parts are blocked",
        "fixed parts are not blocked",
        block_fixed_parts(&game, recorder, &deaths),
    );
    let commands = handler.ok_or_else(|| "what handles commands was not found".to_owned());
    let story = report(
        "deaths: a lost mission starts the story anew",
        "deaths: the failure menu stays",
        commands.clone().and_then(|c| prepare_deaths(&game, c, &deaths)),
    );
    recorder.deaths(handler, story);

    let ledger = SharedLedger::default();
    let giver = report(
        "parts can be given",
        "no parts are given or reset, and chests and Loghunt are unchanged",
        find_giver(&game, config.rewards, &ledger),
    );
    if let Some(giver) = &giver {
        report(
            format_args!("{EMPTY_CHEST} hook: installed, its parts are replaced"),
            "chests give their own parts",
            replace_chests(&game, giver),
        );
        report(
            format_args!("{GIVE_LOGHUNT} hook: installed, its parts are replaced"),
            "Loghunt and arena give their own parts",
            replace_loghunt(&game, giver),
        );
    }
    let garage_menu_opened = Arc::default();
    report(
        format_args!("{RUN_WINDOW} hook: installed"),
        "missions earn no parts, parts are not reset, and the pause menu opens as usual",
        follow_windows(&game, recorder, &garage_menu_opened),
    );
    if config.unlock_all {
        report(
            format_args!("{SHOW_OPPONENT} hook: installed, opponents can be fought in any order"),
            "the arena's opponents still have to be beaten in order",
            open_arena_list(&game),
        );
        report(
            format_args!("{MISSION_MENU} hook: installed, every mission can be replayed"),
            "only missions that were cleared can be replayed",
            open_replay_list(&game),
        );
    }
    report(
        "popup: ready",
        "popup: new parts are given without one",
        prepare_popups(&game),
    );
    recorder.install(&game);
    let photo = (config.pause_button == PauseButton::PhotoMode).then(|| {
        report(
            "photo mode: opens instead of the pause menu",
            "photo mode does not open instead of the pause menu",
            find_photo(&game),
        )
    });
    report(
        "failure menu hook: installed",
        "the pause menu opens as usual",
        commands.and_then(|c| guard_menus(&game.module, c, recorder, config.pause_button, photo.flatten(), &deaths)),
    );
    let records = config.wipe_ng_plus_progress.then(|| {
        report(
            "a full wipe clears arena and Loghunt",
            "a death is no full wipe, only the parts are reset",
            find_records(&game),
        )
    });
    Some(Setup {
        game,
        giver,
        ledger,
        deaths,
        garage_menu_opened,
        records: records.flatten(),
    })
}

/// Finds the function that gives a new game its start. Keeps looking for as long as `patience`.
fn find_reset(module: &GameModule, patience: Duration) -> Found {
    const RETRY: Duration = Duration::from_millis(250);
    let start = Instant::now();
    loop {
        let found = locate::find(module, RESET_PLAYER);
        let left = patience.saturating_sub(start.elapsed());
        if found.unique().is_some() || left.is_zero() {
            return found;
        }
        std::thread::sleep(RETRY.min(left));
    }
}

/// Makes new games start with the kit.
fn replace_start(module: &GameModule, reset: &Found, recorder: &mut Recorder) -> Result<(), String> {
    let function = reset.function(module, RESET_PLAYER)?;
    recorder.before_start(module, function);
    // SAFETY: the pattern identified exactly one place, inside the game's code.
    unsafe { start::replace_start(function) }
}

/// Keeps the game from giving the parts of DLCs in the garage.
fn hide_dlc_parts(game: &Game) -> Result<(), String> {
    // SAFETY: the pattern identified exactly one place, inside the game's code.
    unsafe { grants::hide_dlc_parts(game.function(DLC_PARTS)?) }
}

/// Stops the game from giving parts at fixed points in the story. Returns the function that handles the state machines'
/// commands, which are filtered now.
fn block_fixed_parts(game: &Game, recorder: &Recorder, deaths: &Arc<Deaths>) -> Result<u64, String> {
    let module = &game.module;
    let function = game.function(GIVE_FIXED)?;
    let allow = |item| {
        let allowed = pool::may_be_fixed(item);
        match allowed {
            true => detail!("FIXED {item}: allowed"),
            false => log!("FIXED {item}: BLOCKED"),
        }
        allowed
    };
    let (record, deaths) = (recorder.commands(), Arc::clone(deaths));
    let observer = move |number, values: &dyn Fn() -> Vec<Option<i32>>| {
        record(number, values);
        deaths.check_command(number, values, current_mission)
    };
    // This changes no code, so the game cannot undo it.
    // SAFETY: the pattern identified exactly one place, inside the game's code.
    let at = unsafe { commands::filter_items(module, function, Box::new(allow), Box::new(observer)) }?;
    let places = [at.entry, at.handler].map(|a| format!("+{:#x}", module.rva(a)));
    let others: Vec<_> = at.others.iter().map(|f| format!("+{:#x}", module.rva(*f))).collect();
    detail!(
        "the table for commands has its entry at {}, other callers of {GIVE_FIXED}: [{}]",
        places.join(" for "),
        others.join(", ")
    );
    Ok(at.handler)
}

/// Finds what clears the arena record and the Loghunt.
fn find_records(game: &Game) -> Result<Records, String> {
    let records = Records::find(&game.module, game.function(CLEAR_PROGRESS)?)?;
    let at = records.functions().map(|f| format!("+{:#x}", game.module.rva(f)));
    detail!("the functions that clear records are {}", at.join(" "));
    Ok(records)
}

/// Finds what ends a run. `handler` is the function that handles the state machines' commands.
fn prepare_deaths(game: &Game, handler: u64, deaths: &Deaths) -> Result<Story, String> {
    let story = Story::find(&game.module, handler)?;
    let player = game.player_data().ok_or("the player's data was not found")?;
    detail!("the story starts anew with +{:#x}", game.module.rva(story.restart));
    deaths.prepare(story, player);
    Ok(story)
}

/// Finds what opens photo mode, which takes the place of the pause menu.
fn find_photo(game: &Game) -> Result<Photo, String> {
    let code = game.found.get(START_PHOTO).and_then(Found::unique);
    let flags = code.and_then(|at| PhotoFlags::read(&Process.bytes(at, START_BYTES)?));
    let flags = flags.ok_or("its flag was not found")?;
    detail!("the flags for photo mode are {flags:x?}");
    Ok(Photo::new(flags))
}

/// Keeps the pause menu from opening, if that is wanted, and the results after a death. Starts the story anew when
/// an arena fight is lost, instead of showing the failure menu. No command opens that one in the arena.
fn guard_menus(
    module: &GameModule,
    handler: u64,
    recorder: &Recorder,
    button: PauseButton,
    photo: Option<Photo>,
    deaths: &Arc<Deaths>,
) -> Result<(), String> {
    let function = story::results_and_menu(module, handler).get(1).copied();
    let function = function.ok_or("the failure menu's function was not found")?;
    let gate = Arc::new(Mutex::new(Gate::new(button)));
    let record = recorder.failure_menu(module);
    let (asked, lost) = (Arc::clone(&gate), Arc::clone(deaths));
    let observer = move |values: [u64; 4], callers| {
        let row = current_mission();
        record(values, callers, row);
        // In missions, the command was replaced already if it can be.
        let fight = row.filter(|row| Place::of(*row) == Place::Arena && values[1] as i32 == 1);
        let hidden = fight.is_some_and(|row| lost.begin(&format!("arena fight {row} was lost")));
        lock(&asked).failure_menu(row, hidden, Instant::now());
    };
    // Without it, the two menus cannot be told apart.
    // SAFETY: the code for commands calls it with four whole numbers.
    unsafe { trace::observe::<0>(function, Box::new(observer)) }?;
    detail!("the failure menu's function is +{:#x}", module.rva(function));
    let (record, deaths) = (recorder.menus(module), Arc::clone(deaths));
    game_thread::guard(move |step| {
        let name = window_name(step);
        if name == RESULTS && deaths.hides_results() {
            detail!("MENU {RESULTS} stays closed, mission row {:?}", current_mission());
            return Opening::Refuse;
        }
        if name != MAIN_MENU {
            return Opening::Allow;
        }
        let row = current_mission();
        let opening = lock(&gate).open(row, Instant::now());
        record(step, row, opening);
        // Nothing is to hold up the way to the garage.
        if let Some(photo) = &photo
            && opening == Opening::Photo
            && !deaths.running()
        {
            photo.open();
        }
        opening
    });
    Ok(())
}

/// Finds what giving parts takes.
fn find_giver(game: &Game, rewards: Rewards, ledger: &SharedLedger) -> Result<Giver, String> {
    Ok(Giver {
        add_item: game.function(ANNOUNCE_ITEM)?,
        player: game.player_data().ok_or("the player's data was not found")?,
        flags: game.event_flags(),
        rewards,
        ledger: Arc::clone(ledger),
    })
}

/// Makes chests give random parts.
fn replace_chests(game: &Game, giver: &Giver) -> Result<(), String> {
    let function = game.function(EMPTY_CHEST)?;
    // SAFETY: the pattern identified exactly one place, inside the game's code.
    unsafe { giver.clone().replace_chests(function) }
}

/// Makes Loghunt and the arena give random parts.
fn replace_loghunt(game: &Game, giver: &Giver) -> Result<(), String> {
    let functions = Functions {
        give_all: game.function(GIVE_LOGHUNT)?,
        state: game.function(LOGHUNT_STATE)?,
        grow: game.function(LOGHUNT_GROW)?,
    };
    // SAFETY: each pattern identified exactly one place, inside the game's code.
    unsafe { giver.clone().replace_loghunt(functions) }
}

/// Lets the player fight the arena's opponents in any order.
fn open_arena_list(game: &Game) -> Result<(), String> {
    let functions = arena::Functions {
        show: game.function(SHOW_OPPONENT)?,
        selected: game.function(SELECTED_OPPONENT)?,
        look: game.function(OPPONENT_LOOK)?,
    };
    // SAFETY: each pattern identified exactly one place, inside the game's code.
    unsafe { arena::open_list(functions) }
}

/// Lets the player replay any mission, once the rules know them all.
fn open_replay_list(game: &Game) -> Result<(), String> {
    let (menu, grow) = (game.function(MISSION_MENU)?, game.function(GROW_LIST)?);
    // SAFETY: each pattern identified one place, inside the game's code.
    unsafe { replay::open_list(menu, grow) }
}

/// Follows the windows that open. Nearly everything that the rules do on the game's thread depends on that.
fn follow_windows(game: &Game, recorder: &Recorder, garage_menu_opened: &Arc<AtomicBool>) -> Result<(), String> {
    let (record, garage_menu_opened) = (recorder.windows(&game.module), Arc::clone(garage_menu_opened));
    let opened = move |Window { step, window, parent }| {
        let name = window_name(step);
        if name == GARAGE_MENU {
            garage_menu_opened.store(true, Relaxed);
        }
        record(&name, step, window, parent);
    };
    // SAFETY: the pattern identified one place, inside the game's code.
    unsafe { game_thread::install(game.function(RUN_WINDOW)?, opened) }
}

/// Finds what shows new parts to the player.
fn prepare_popups(game: &Game) -> Result<(), String> {
    let create = game.function(REWARD_POPUP)?;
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
    Ok(())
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
