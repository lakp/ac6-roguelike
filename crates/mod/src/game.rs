//! Where the running game keeps what the rules go by.

use crate::{death, detail};
use ac6rl_core::flags::{self, Snapshot};
use ac6rl_core::inventory::Inventory;
use ac6rl_core::memory::Memory;
use ac6rl_core::params::Tables;
use ac6rl_core::start::{Parts, playthrough};
use ac6rl_game::locate::{self, EVENT_FLAG_MAN, Found, GAME_DATA_MAN};
use ac6rl_game::module::GameModule;
use ac6rl_game::process::Process;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// In `CSEventState`: the row of the current mission in `MissionParam`, or -1. The garage has one too.
const CURRENT_MISSION: u64 = 0x24;
/// In `GameDataMan`: the count of playthroughs, from 0.
const PLAYTHROUGH: u64 = 0x170;
const IN_GARAGE: u32 = 5011;
const SORTIE_LOADING: u32 = 5084;

/// Where the game keeps the pointer to `GameDataMan`, which leads to all that the player has.
#[derive(Clone, Copy, Debug)]
pub struct PlayerData(pub u64);

impl PlayerData {
    /// Address of `GameDataMan`.
    pub fn address(self) -> Option<u64> {
        Process.ptr(self.0)
    }

    pub fn inventory(self) -> Option<Inventory> {
        Inventory::read(&Process, self.address()?)
    }

    /// The parts, in the inventory and on the AC.
    pub fn parts(self) -> Result<Parts, String> {
        let address = self.address().ok_or("the player's data is not there")?;
        Parts::read(&Process, address).map_err(|e| e.to_string())
    }

    /// The count of playthroughs.
    pub fn playthrough(self) -> Option<i32> {
        playthrough(&Process, self.address()?)
    }

    /// Returns whether it could be set.
    pub fn set_playthrough(self, count: i32) -> bool {
        // SAFETY: the game's own counter, and nothing else.
        self.address()
            .is_some_and(|at| unsafe { Process.write(at + PLAYTHROUGH, &count.to_le_bytes()) })
    }
}

/// Where the game keeps the pointer to `EventFlagMan`, which has the event flags.
#[derive(Clone, Copy, Debug)]
pub struct EventFlags(pub u64);

impl EventFlags {
    /// All of them.
    pub fn read(self) -> Option<Snapshot> {
        Snapshot::read(&Process, Process.ptr(self.0)?, u32::MAX)
    }

    pub fn is_on(self, flag: u32) -> Option<bool> {
        let (address, mask) = self.locate(flag)?;
        Some(Process.u8(address)? & mask != 0)
    }

    /// Returns whether it could be set.
    pub fn set(self, flag: u32, on: bool) -> bool {
        let Some((address, mask)) = self.locate(flag) else {
            return false;
        };
        let new = |old: u8| if on { old | mask } else { old & !mask };
        // SAFETY: changes one event flag, which the game's scripts do all the time.
        Process
            .u8(address)
            .is_some_and(|old| unsafe { Process.write(address, &[new(old)]) })
    }

    /// The byte that a flag is in, and its bit there.
    fn locate(self, flag: u32) -> Option<(u64, u8)> {
        flags::locate(&Process, Process.ptr(self.0)?, flag)
    }
}

pub struct Game {
    pub module: GameModule,
    /// What the patterns found, by name.
    pub found: BTreeMap<&'static str, Found>,
    /// Addresses of the pointers to the game's objects.
    singletons: BTreeMap<String, u64>,
    next_singletons: Instant,
}

impl Game {
    pub fn new(module: GameModule, found: BTreeMap<&'static str, Found>) -> Self {
        Self {
            module,
            found,
            singletons: BTreeMap::new(),
            next_singletons: Instant::now(),
        }
    }

    /// Looks for objects that the game has made since.
    pub fn refresh(&mut self) {
        const INTERVAL: Duration = Duration::from_secs(5);
        if Instant::now() < self.next_singletons {
            return;
        }
        self.next_singletons = Instant::now() + INTERVAL;
        let now = locate::singletons();
        if now.len() == self.singletons.len() {
            return;
        }
        detail!("--- singletons: {} known", now.len());
        for (name, slot) in now.iter().filter(|(n, _)| !self.singletons.contains_key(*n)) {
            detail!("  {name} at +{:#x}", self.module.rva(*slot));
        }
        for (name, site) in [("CSEventFlagMan", EVENT_FLAG_MAN), ("GameDataMan", GAME_DATA_MAN)] {
            let pattern = self.found.get(site).map(|f| &f.targets[..]).unwrap_or_default();
            let agrees = now.get(name).map(|slot| pattern.contains(slot));
            detail!("{name}: singleton and pattern agree: {agrees:?}");
        }
        self.singletons = now;
    }

    /// Address of the pointer to an object.
    pub fn slot(&self, name: &str) -> Option<u64> {
        self.singletons.get(name).copied()
    }

    /// An object, by the first of these names that is known.
    pub fn instance(&self, names: &[&str]) -> Option<u64> {
        Process.ptr(names.iter().find_map(|n| self.slot(n))?)
    }

    /// If its pattern leaves no doubt.
    pub fn event_flags(&self) -> Option<EventFlags> {
        self.found.get(EVENT_FLAG_MAN).and_then(Found::unique).map(EventFlags)
    }

    /// The same.
    pub fn player_data(&self) -> Option<PlayerData> {
        self.found.get(GAME_DATA_MAN).and_then(Found::unique).map(PlayerData)
    }

    pub fn flags(&self) -> Option<Snapshot> {
        self.event_flags()?.read()
    }

    pub fn inventory(&self) -> Option<Inventory> {
        self.player_data()?.inventory()
    }

    pub fn playthrough(&self) -> Option<i32> {
        self.player_data()?.playthrough()
    }

    pub fn is_first_playthrough(&self) -> bool {
        self.playthrough() == Some(0)
    }

    pub fn current_mission(&self) -> Option<i32> {
        Process.i32(self.instance(&["CSEventState"])? + CURRENT_MISSION)
    }

    /// The count of playthroughs goes back to 0 there. An ending passes through the same row.
    pub fn at_title(&self) -> bool {
        let nowhere = self.current_mission().is_some_and(|row| row < 0);
        nowhere && self.playthrough().is_none_or(|p| p == 0) && !death::running()
    }

    pub fn tables(&self) -> Option<Tables> {
        Tables::read(
            &Process,
            self.instance(&["CSRegulationManager", "SoloParamRepository"])?,
        )
    }

    /// One of the game's functions, if its pattern leaves no doubt about it.
    pub fn function(&self, name: &str) -> Option<u64> {
        let found = self.found.get(name).and_then(Found::unique);
        found.filter(|f| self.module.is_code(*f))
    }

    /// The same for one that may have others like it. `at` is where it is on 1.09.1.
    pub fn known(&self, name: &str, at: u64) -> Option<u64> {
        let expected = self.module.base + at;
        let found = self.found.get(name)?;
        let expected = found.targets.contains(&expected).then_some(expected);
        self.function(name).or(expected.filter(|f| self.module.is_code(*f)))
    }
}

/// Row of the current mission, for the game's thread.
pub fn current_row() -> Option<i32> {
    let slot = locate::singletons().get("CSEventState").copied()?;
    Process.i32(Process.ptr(slot)? + CURRENT_MISSION)
}

pub fn in_garage(flags: &Snapshot) -> bool {
    flags.is_set(IN_GARAGE) && !flags.is_set(SORTIE_LOADING)
}
