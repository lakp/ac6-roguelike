//! Where the running game keeps what the rules go by.

use ac6rl_core::flags::{self, Snapshot};
use ac6rl_core::inventory::Inventory;
use ac6rl_core::memory::Memory;
use ac6rl_core::mission::Place;
use ac6rl_core::params::Tables;
use ac6rl_core::start::Parts;
use ac6rl_game::locate::{self, EVENT_FLAG_MAN, Found, GAME_DATA_MAN};
use ac6rl_game::module::GameModule;
use ac6rl_game::process::Process;
use std::collections::BTreeMap;

/// In `CSEventState`: the row of the current mission in `MissionParam`, or -1. The garage has one too.
const CURRENT_MISSION: u64 = 0x24;
/// In `GameDataMan`: the count of playthroughs, from 0.
pub const PLAYTHROUGH: u64 = 0x170;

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
        Process.i32(self.address()? + PLAYTHROUGH)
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

/// Address of an object, by the first of these names that is known.
pub fn instance(names: &[&str]) -> Option<u64> {
    Process.ptr(names.iter().find_map(|n| locate::singleton(n))?)
}

/// Row of the current mission in `MissionParam`.
pub fn current_mission() -> Option<i32> {
    Process.i32(instance(&["CSEventState"])? + CURRENT_MISSION)
}

/// The game's tables, once they are loaded.
pub fn tables() -> Option<Tables> {
    Tables::read(&Process, instance(&["CSRegulationManager", "SoloParamRepository"])?)
}

/// What the patterns found.
pub struct Game {
    pub module: GameModule,
    /// By name.
    pub found: BTreeMap<&'static str, Found>,
}

impl Game {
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

    /// The count of playthroughs goes back to 0 there. An ending, and a story that begins anew, pass through the same
    /// row.
    pub fn at_title(&self) -> bool {
        let nowhere = current_mission().is_some_and(|row| Place::of(row) == Place::None);
        nowhere && self.playthrough().is_none_or(|p| p == 0)
    }

    /// One of the game's functions, or why it cannot be used.
    pub fn function(&self, name: &str) -> Result<u64, String> {
        let found = self.found.get(name).and_then(Found::unique);
        let function = found.filter(|f| self.module.is_code(*f));
        function.ok_or_else(|| format!("{name} was not found with certainty"))
    }
}
