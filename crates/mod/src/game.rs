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
pub const PLAYTHROUGH: u64 = 0x170;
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

    /// An object, by the first of these names that is known. Failing that, by a pattern.
    pub fn instance(&self, names: &[&str], site: Option<&str>) -> Option<u64> {
        let named = names.iter().find_map(|n| self.slot(n));
        let slot = named.or_else(|| self.found.get(site?)?.targets.first().copied())?;
        Process.ptr(slot)
    }

    pub fn event_flag_man(&self) -> Option<u64> {
        self.instance(&["CSEventFlagMan"], Some(EVENT_FLAG_MAN))
    }

    pub fn flags(&self) -> Option<Snapshot> {
        Snapshot::read(&Process, self.event_flag_man()?, u32::MAX)
    }

    pub fn flag_is_on(&self, flag: u32) -> bool {
        let place = self.event_flag_man().and_then(|m| flags::locate(&Process, m, flag));
        place.is_some_and(|(at, mask)| Process.u8(at).is_some_and(|b| b & mask != 0))
    }

    pub fn game_data_man(&self) -> Option<u64> {
        self.instance(&["GameDataMan"], Some(GAME_DATA_MAN))
    }

    /// For what changes the player's data: only if the pattern leaves no doubt.
    pub fn player_data(&self) -> Option<PlayerData> {
        self.found.get(GAME_DATA_MAN).and_then(Found::unique).map(PlayerData)
    }

    pub fn inventory(&self) -> Option<Inventory> {
        Inventory::read(&Process, self.game_data_man()?)
    }

    pub fn playthrough(&self) -> Option<i32> {
        playthrough(&Process, self.game_data_man()?)
    }

    pub fn is_first_playthrough(&self) -> bool {
        self.playthrough() == Some(0)
    }

    pub fn current_mission(&self) -> Option<i32> {
        Process.i32(self.instance(&["CSEventState"], None)? + CURRENT_MISSION)
    }

    /// The count of playthroughs goes back to 0 there. An ending passes through the same row.
    pub fn at_title(&self) -> bool {
        let nowhere = self.current_mission().is_some_and(|row| row < 0);
        nowhere && self.playthrough().is_none_or(|p| p == 0) && !death::running()
    }

    pub fn tables(&self) -> Option<Tables> {
        Tables::read(
            &Process,
            self.instance(&["CSRegulationManager", "SoloParamRepository"], None)?,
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

/// Returns whether it could be set.
pub fn set_flag(manager: u64, flag: u32, on: bool) -> bool {
    let Some((address, mask)) = flags::locate(&Process, manager, flag) else {
        return false;
    };
    let new = |old: u8| if on { old | mask } else { old & !mask };
    // SAFETY: changes one event flag, which the game's scripts do all the time.
    Process
        .u8(address)
        .is_some_and(|old| unsafe { Process.write(address, &[new(old)]) })
}
