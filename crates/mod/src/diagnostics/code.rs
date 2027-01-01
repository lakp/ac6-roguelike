//! Saves the machine code of functions, and who uses them, to be read offline.

use crate::{log, photo};
use ac6rl_core::memory::Memory;
use ac6rl_game::capture::Capture;
use ac6rl_game::locate;
use ac6rl_game::module::GameModule;
use ac6rl_game::process::Process;
use ac6rl_game::story::{self, Story};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::Write;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

/// Saves from several threads.
pub type SharedSaver = Arc<Mutex<CodeSaver>>;

/// Writes the machine code of functions to a file: one line for each, with its relative address
/// and its bytes.
pub struct CodeSaver {
    capture: Capture,
    file: Option<File>,
}

impl CodeSaver {
    pub fn new(enabled: bool) -> Self {
        Self {
            capture: Capture::default(),
            file: enabled.then(|| log::side_file("ac6-roguelike.code.txt").ok()).flatten(),
        }
    }

    /// Saves a function and those it calls, up to `depth` levels down, and returns how many.
    pub fn save(&mut self, game: &GameModule, root: u64, depth: u32) -> usize {
        let Some(file) = &mut self.file else { return 0 };
        let functions = self.capture.tree(game, root, depth);
        Self::write(file, game, &functions)
    }

    /// Saves the functions of a class in the same way.
    pub fn save_class(&mut self, game: &GameModule, table: u64, depth: u32) -> usize {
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

pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let digit = |d: u8| char::from(DIGITS[usize::from(d)]);
    bytes.iter().flat_map(|b| [digit(b >> 4), digit(b & 15)]).collect()
}

/// Saves the code of the classes it is sent, on another thread, because that takes a while.
pub fn class_saver(module: &GameModule, code: &SharedSaver) -> Sender<u64> {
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

/// Saves the code that makes menus, on another thread. It is sent the classes of the objects that make their
/// windows, which only the code that asks for a menu uses.
pub fn maker_saver(module: &GameModule, code: &SharedSaver) -> Sender<u64> {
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
            let mut saved = code.save_class(&game, table, 3);
            for function in makers.into_iter().take(MOST).chain(callers.into_iter().take(MOST)) {
                saved += code.save(&game, function, 3);
            }
            log!("  {saved} functions saved");
        }
    });
    classes
}

/// Saves the functions at these offsets, and those they call, on another thread.
pub fn save_list(module: &GameModule, code: &SharedSaver, offsets: impl Iterator<Item = u64> + Send + 'static) {
    let (game, code) = (module.clone(), Arc::clone(code));
    std::thread::spawn(move || {
        let started = Instant::now();
        let mut saved = 0;
        for at in offsets.filter(|at| *at < game.size) {
            // Others may be waiting for it.
            let mut code = code.lock().unwrap_or_else(PoisonError::into_inner);
            saved += code.save(&game, game.base + at, 3);
        }
        let ms = started.elapsed().as_millis();
        log!("code of the lists: {saved} functions saved in {ms} ms");
    });
}

/// Saves the functions that use these, and those that use them in turn, on another thread. Searches all of the game's
/// code for each.
pub fn save_users(module: &GameModule, code: &SharedSaver, functions: Vec<(&'static str, u64)>) {
    /// More than these are not about one thing.
    const MOST: usize = 30;
    let (game, code) = (module.clone(), Arc::clone(code));
    std::thread::spawn(move || {
        for (name, function) in functions {
            let started = Instant::now();
            let users = locate::callers(&game, function);
            let further = users.iter().take(MOST).flat_map(|u| locate::callers(&game, *u));
            let all: BTreeSet<_> = users.iter().copied().chain(further).collect();
            let mut saved = 0;
            for user in &all {
                // Others may be waiting for it.
                let mut code = code.lock().unwrap_or_else(PoisonError::into_inner);
                saved += code.save(&game, *user, 1);
            }
            let places: Vec<_> = users.iter().map(|u| format!("+{:#x}", game.rva(*u))).collect();
            let ms = started.elapsed().as_millis();
            log!(
                "users of {name}: {}, {saved} functions saved in {ms} ms",
                places.join(" ")
            );
        }
    });
}

/// Logs the return addresses it is sent, and saves the code there, on another thread.
pub fn trace_saver(
    module: &GameModule,
    code: &SharedSaver,
    why: &'static str,
) -> impl Fn(Vec<u64>) + Send + Sync + use<> {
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

/// Saves the code for what is still unknown about deaths: how the menus that pause a mission or follow
/// a loss are made, and what goes back to the garage. Takes seconds, so this runs on its own thread.
pub fn save_menu_code(
    module: GameModule,
    handler: u64,
    story: Story,
    slots: [Option<u64>; 2],
    code: &Mutex<CodeSaver>,
) {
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
    let texts = locate::texts(&module, super::MAIN_MENU);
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
