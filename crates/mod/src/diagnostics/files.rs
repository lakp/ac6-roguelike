//! Saves event scripts, state machines and menus, each to a file of its own.

use super::code::hex;
use crate::log;
use ac6rl_core::esd;
use ac6rl_core::memory::Memory;
use ac6rl_game::module::GameModule;
use ac6rl_game::objects;
use ac6rl_game::process::Process;
use ac6rl_game::scripts;
use std::collections::BTreeSet;
use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

/// Saves event scripts, each once per session.
#[derive(Debug, Default)]
pub struct ScriptSaver {
    file: Option<File>,
    /// Hashes, because copies of the scripts would be found by the next search.
    saved: BTreeSet<u64>,
}

impl ScriptSaver {
    /// Writes one line per new script: what prompted the search, address, and contents.
    pub fn run(&mut self, reason: &str) {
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
pub struct MachineSaver {
    file: Option<File>,
    saved: BTreeSet<String>,
}

impl MachineSaver {
    pub fn run(&mut self, repository: u64) {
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

/// Describes the objects behind the windows it is sent, a moment after they opened.
pub fn menu_saver(module: &GameModule) -> Sender<(String, u64)> {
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
