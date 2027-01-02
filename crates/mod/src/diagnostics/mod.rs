//! Records what the game does, for developers. The rules do not depend on any of this: the public build has
//! `no_diagnostics.rs` in its place. docs/diagnostics.md tells what gets recorded.

mod arena;
mod code;
mod files;
mod hooks;
mod missions;
mod state;

use crate::game::{self, Game};
use crate::log;
use ac6rl_core::config::{Config, Diagnostics};
use ac6rl_core::flags::Snapshot;
use ac6rl_core::memory::Memory;
use ac6rl_core::mission::Place;
use ac6rl_core::pause::Opening;
use ac6rl_core::sync::lock;
use ac6rl_core::watch::Muter;
use ac6rl_game::locate::{
    self, ADD_FROM_CHEST, CLEAR_PROGRESS, EQUIP, EVENT_FLAG_MAN, Found, GAME_DATA_MAN, GET_UNLOCKS, GIVE_FIXED,
    GIVE_LOGHUNT, IS_BEATEN, NEW_GAME, REMOVE_ITEM, RESET_PLAYER, REWARD_POPUP, RUN_WINDOW, SET_HEALTH, START_PHOTO,
};
use ac6rl_game::module::GameModule;
use ac6rl_game::process::Process;
use ac6rl_game::story::Story;
use code::{CodeSaver, SharedSaver};
use files::{MachineSaver, ScriptSaver};
pub use hooks::hits;
use state::State;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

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
/// The window with the menu that pauses a mission, and the failure menu.
const MAIN_MENU: &str = "01_MainMenu";
/// The one with the results of an arena fight. It opened after every fight won so far, and after none lost.
const ARENA_RESULTS: &str = "02_NpcArenaResult";
/// Part of the names of the windows with the arena's opponents.
const ARENA_LIST: &str = "AcArena";
/// Set when the one with the results opens.
static ARENA_RESULTS_OPENED: AtomicBool = AtomicBool::new(false);
/// Set by F9: what was muted gets logged again.
static UNMUTE: [AtomicBool; 3] = [const { AtomicBool::new(false) }; 3];

pub struct Recorder {
    settings: Diagnostics,
    code: SharedSaver,
    /// The function for commands, and what else the recording of the menus' code takes.
    menu_code: Option<(u64, Story)>,
    state: State,
    /// Addresses of the pointers to the game's objects, and when to look for more.
    singletons: BTreeMap<String, u64>,
    next_singletons: Instant,
    mission: Option<i32>,
    /// When to save the current mission's scripts, if that is still to be done.
    scripts_due: Option<Instant>,
    scripts: Arc<Mutex<ScriptSaver>>,
    machines: MachineSaver,
}

impl Recorder {
    pub fn new(config: &Config) -> Self {
        let settings = config.diagnostics;
        Self {
            settings,
            code: Arc::new(Mutex::new(CodeSaver::new(settings.save_code))),
            menu_code: None,
            state: State::new(),
            singletons: BTreeMap::new(),
            next_singletons: Instant::now(),
            mission: None,
            scripts_due: None,
            scripts: Arc::default(),
            machines: MachineSaver::default(),
        }
    }

    /// The function that resets the player's data is about to be replaced.
    pub fn before_start(&mut self, module: &GameModule, function: u64) {
        let saved = self.code().save(module, function, 1);
        log!("code of {RESET_PLAYER}: {saved} functions saved");
    }

    /// Hooks overwrite the start of a function, so this is the time to look at them.
    pub fn before_hooks(&mut self, game: &Game) {
        for (name, f) in &game.found {
            log_site(&game.module, name, f);
        }
        for (name, depth) in CODE_WANTED {
            if let Some(address) = game.found.get(name).and_then(Found::unique) {
                let saved = self.code().save(&game.module, address, depth);
                log!("code of {name}: {saved} functions saved");
            }
        }
        let arena = [IS_BEATEN, GET_UNLOCKS].map(|name| Some((name, game.found.get(name)?.unique()?)));
        let mut arena: Vec<_> = arena.into_iter().flatten().collect();
        arena.push(("SetOpponent", game.module.base + arena::SET_OPPONENT));
        code::save_list(&game.module, &self.code, arena::code().chain(missions::code()));
        code::save_users(&game.module, &self.code, arena);
        arena::prepare(game);
    }

    /// `handler` is the function that handles the state machines' commands.
    pub fn deaths(&mut self, handler: Option<u64>, story: Option<Story>) {
        self.menu_code = handler.zip(story);
        self.state.story = story;
    }

    pub fn install(&mut self, game: &Game) {
        if self.settings.hook_grants {
            hooks::install(game, &self.code);
        }
    }

    /// For each command of the state machines.
    pub fn commands(&self) -> impl Fn(i32, &dyn Fn() -> Vec<Option<i32>>) + Send + Sync + use<> {
        hooks::commands()
    }

    /// For each call to the function that opens the failure menu, with its parameters, callers and the mission.
    pub fn failure_menu(&self, module: &GameModule) -> impl Fn([u64; 4], Vec<u64>, Option<i32>) + Send + Sync + use<> {
        let record = code::trace_saver(module, &self.code, "  opened by");
        move |[_, kind, b, c], callers, row| {
            log!("FAILURE MENU asked for with [{kind:x}, {b:x}, {c:x}], mission row {row:?}");
            record(callers);
        }
    }

    /// For each time that the menu for pausing is about to open, with its step, the mission and what was decided.
    pub fn menus(&self, module: &GameModule) -> impl Fn(u64, Option<i32>, Opening) + Send + Sync + use<> {
        /// In a step: the object that makes its window.
        const MAKER: u64 = 0xA8;
        const LOGGED: u32 = 50;
        let makers = code::maker_saver(module, &self.code);
        let last = Mutex::new((None, Muter::new(LOGGED)));
        move |step, row, opening| {
            // One that has to wait is asked about in each frame.
            let mut last = lock(&last);
            let again = last.0.replace((step, opening)) == Some((step, opening)) && opening == Opening::Wait;
            if !again && last.1.check(opening).is_some() {
                log!("MENU {MAIN_MENU} is about to open, mission row {row:?}: {opening:?}");
                let _ = Process
                    .ptr(step + MAKER)
                    .and_then(|m| Process.ptr(m))
                    .map(|t| makers.send(t));
            }
        }
    }

    /// For each window that opens, with its name, step, address and parent.
    pub fn windows(&self, module: &GameModule) -> impl Fn(&str, u64, u64, u64) + Send + Sync + use<> {
        let game = module.clone();
        let classes = code::class_saver(module, &self.code);
        let makers = code::maker_saver(module, &self.code);
        let menus = files::menu_saver(module);
        let muter = Mutex::new(Muter::new(4));
        move |name, step, window, parent| {
            if name == ARENA_RESULTS {
                ARENA_RESULTS_OPENED.store(true, Relaxed);
            }
            let wanted = name == MAIN_MENU;
            if wanted {
                let _ = menus.send((name.to_owned(), window));
            }
            let mut muter = lock(&muter);
            if UNMUTE[1].swap(false, Relaxed) {
                muter.reset();
            }
            // Different windows can be of the same class.
            if muter.check(name.to_owned()).is_none() {
                return;
            }
            drop(muter);
            log!(
                "WINDOW {name} opened by step {step:x}: {}, parent {}",
                describe(&game, window),
                describe(&game, parent)
            );
            let _ = [window, parent].map(|o| Process.ptr(o).map(|table| classes.send(table)));
            if name == arena::LIST {
                for class in arena::opened(&game, window) {
                    let _ = makers.send(class);
                }
            }
            if name == missions::LIST {
                missions::opened(window);
            }
            if name.contains(ARENA_LIST) {
                let _ = Process.ptr(window).map(|table| makers.send(table));
            }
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

    /// Runs often. `restarting` tells whether the story is beginning anew.
    pub fn follow(&mut self, game: &Game, restarting: bool) {
        self.state.follow(game, restarting);
    }

    /// The garage's menu has just opened, and the parts were not reset yet.
    pub fn arrived(&mut self, game: &Game) {
        self.state.arrived(game);
    }

    pub fn poll(&mut self, game: &Game, flags: Option<&Snapshot>) {
        self.poll_singletons(game);
        if let Some(slot) = locate::singleton("CSEventState")
            && let Some((handler, story)) = self.menu_code.take()
        {
            let (module, code) = (game.module.clone(), Arc::clone(&self.code));
            let slots = [Some(slot), locate::singleton("CSMissionMan")];
            std::thread::spawn(move || code::save_menu_code(module, handler, story, slots, &code));
        }
        self.state.poll(game, flags);
        if let Some(now) = game::current_mission() {
            self.poll_mission(now);
        }
    }

    /// Logs the objects that the game has made since the last time.
    fn poll_singletons(&mut self, game: &Game) {
        const INTERVAL: Duration = Duration::from_secs(5);
        if Instant::now() < self.next_singletons {
            return;
        }
        self.next_singletons = Instant::now() + INTERVAL;
        let now = locate::singletons();
        if now.len() == self.singletons.len() {
            return;
        }
        log!("--- singletons: {} known", now.len());
        for (name, slot) in now.iter().filter(|(n, _)| !self.singletons.contains_key(*n)) {
            log!("  {name} at +{:#x}", game.module.rva(*slot));
        }
        for (name, site) in [("CSEventFlagMan", EVENT_FLAG_MAN), ("GameDataMan", GAME_DATA_MAN)] {
            let pattern = game.found.get(site).map(|f| &f.targets[..]).unwrap_or_default();
            let agrees = now.get(name).map(|slot| pattern.contains(slot));
            log!("{name}: singleton and pattern agree: {agrees:?}");
        }
        self.singletons = now;
    }

    /// Saves the scripts of each mission once it has had time to load.
    fn poll_mission(&mut self, now: i32) {
        /// Time for a mission's scripts to load after it becomes the current one.
        const SCRIPT_DELAY: Duration = Duration::from_secs(10);
        if self.mission != Some(now) {
            let before = self.mission.replace(now);
            let results = ARENA_RESULTS_OPENED.swap(false, Relaxed);
            if let Some(fight) = before.filter(|row| Place::of(*row) == Place::Arena) {
                log!("ARENA: fight {fight} ended, now in row {now}, its results were shown: {results}");
            }
            missions::log_marks();
            self.scripts_due = (now > 0).then(|| Instant::now() + SCRIPT_DELAY);
        }
        if self.scripts_due.take_if(|due| Instant::now() >= *due).is_some() && self.settings.save_scripts {
            self.save_scripts(&now.to_string());
            if let Some(repository) = game::instance(&["EsdRepository"]) {
                self.machines.run(repository);
            }
        }
    }

    /// F9 was pressed.
    pub fn marker(&mut self, game: &Game) {
        UNMUTE.iter().for_each(|u| u.store(true, Relaxed));
        arena::log_list(&game.module);
        self.state.marker();
        if self.settings.save_scripts {
            self.save_scripts("marker");
        }
    }

    /// Searches on another thread, because it takes seconds. Does nothing if one is running.
    fn save_scripts(&self, reason: &str) {
        let (saver, reason) = (Arc::clone(&self.scripts), reason.to_owned());
        std::thread::spawn(move || {
            if let Ok(mut saver) = saver.try_lock() {
                saver.run(&reason);
            }
        });
    }

    fn code(&self) -> MutexGuard<'_, CodeSaver> {
        lock(&self.code)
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
