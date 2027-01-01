//! Records what changes in the objects that hold the arena record, the Loghunt and OS tuning. Which is
//! where is not known yet.

use crate::log;
use ac6rl_core::heap::Copy;
use ac6rl_core::memory::Memory;
use ac6rl_core::watch::{Muter, Verdict};
use ac6rl_game::module::GameModule;
use ac6rl_game::process::Process;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Where `GameDataMan` has the pointers to them, as the game's own function for clearing them does.
const OBJECTS: [u64; 12] = [0x38, 0x40, 0x48, 0x50, 0x58, 0x60, 0x68, 0x70, 0x78, 0x80, 0x90, 0xA0];
const MOST_PIECES: usize = 250;
/// More at once means that a save was loaded, or the story began anew.
const BULK: usize = 60;

pub struct Recorder {
    module: GameModule,
    copies: BTreeMap<u64, Copy>,
    muter: Muter<(u64, u64)>,
    /// Classes by the address of their table of functions: whether to leave them out.
    classes: BTreeMap<u64, bool>,
    next: Instant,
}

impl Recorder {
    pub fn new(module: GameModule, mute_after: u32) -> Self {
        Self {
            module,
            copies: BTreeMap::new(),
            muter: Muter::new(mute_after),
            classes: BTreeMap::new(),
            next: Instant::now(),
        }
    }

    /// Logs changes, at most every two seconds. `game_data` is the address of `GameDataMan`.
    pub fn poll(&mut self, game_data: u64) {
        const INTERVAL: Duration = Duration::from_secs(2);
        if Instant::now() < self.next {
            return;
        }
        let started = Instant::now();
        self.read(game_data);
        // Never spend more than a twentieth of the time on this.
        self.next = Instant::now() + INTERVAL.max(started.elapsed() * 20);
    }

    /// Logs everything they hold.
    pub fn log_all(&mut self, game_data: u64) {
        self.muter.reset();
        self.read(game_data);
        for (offset, copy) in &self.copies {
            log!("PROGRESS +{offset:#x}: {} pieces", copy.len());
            for line in copy.lines() {
                log!("  {line}");
            }
        }
    }

    fn read(&mut self, game_data: u64) {
        let roots = OBJECTS.map(|offset| (offset, Process.ptr(game_data + offset)));
        // They belong to each other, or to what the rest of the recording covers.
        let player = Process.ptr(game_data + 8);
        let others: Vec<_> = roots
            .iter()
            .filter_map(|r| r.1)
            .chain(player)
            .chain([game_data])
            .collect();
        for (offset, root) in roots.iter().filter_map(|(offset, root)| Some((*offset, (*root)?))) {
            let (module, classes) = (&self.module, &mut self.classes);
            let skip = |at: u64, first: u64| {
                let leave_out = |at| module.class_of(at).is_some_and(|name| name.contains("Allocator"));
                module.contains(at)
                    || others.contains(&at)
                    || (module.contains(first) && *classes.entry(first).or_insert_with(|| leave_out(at)))
            };
            let new = Copy::read(&Process, root, MOST_PIECES, skip);
            let Some(old) = self.copies.get(&offset) else {
                let class = self.module.class_of(root).unwrap_or_else(|| "no class".into());
                log!("PROGRESS +{offset:#x}: {class}, {} pieces", new.len());
                self.copies.insert(offset, new);
                continue;
            };
            let changes = new.changes_since(old);
            if changes.len() > BULK {
                log!(
                    "PROGRESS +{offset:#x}: {} changes at once, now {} pieces",
                    changes.len(),
                    new.len()
                );
            } else {
                for (key, text) in changes {
                    let last = match self.muter.check((offset, key)) {
                        Verdict::Skip => continue,
                        Verdict::Log => "",
                        Verdict::LogLast => " (muted from now on)",
                    };
                    log!("PROGRESS +{offset:#x}: {text}{last}");
                }
            }
            self.copies.insert(offset, new);
        }
    }
}
