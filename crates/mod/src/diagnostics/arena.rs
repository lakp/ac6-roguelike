//! Records what locks the arena's opponents.

use super::describe;
use crate::game::Game;
use crate::log;
use ac6rl_core::memory::Memory;
use ac6rl_core::params::{Tables, Unlock};
use ac6rl_game::locate::{IS_BEATEN, IS_UNLOCKED};
use ac6rl_game::module::GameModule;
use ac6rl_game::process::Process;
use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock, PoisonError};

/// The window with the list of opponents.
pub const LIST: &str = "02_AcArena_Select";

/// Code behind that window which following its calls did not reach, where it is on 1.09.1: what makes the entries and
/// the rows, picks one, and tells whether a row can be picked.
pub const CODE: [u64; 27] = [
    0xDF_50C0, 0xDF_52B0, 0xDF_52C0, 0xDF_33D0, 0xDF_34C0, 0xDF_49D0, 0xDF_4E20, 0xDF_76C0, 0xF1_35C0, 0xF1_3730,
    0xF1_3790, 0xF1_4410, 0xF1_4630, 0xF1_5DF0, 0xF1_86A0, 0xF1_90F0, 0xF0_EB40, 0xF0_EF30, 0xF1_0D80, 0xF1_21D0,
    0xAF_DD30, 0xAF_DEE0, 0xA5_D450, 0xC7_7880, 0xC7_9B90, 0x158_C0E0, 0x47_D8D0,
];
/// What sets the opponent to fight. Its users include the code for picking a row.
pub const SET_OPPONENT: u64 = 0xA5_D450;

type IsUnlocked = unsafe extern "system" fn(u8, i32) -> bool;
type IsBeaten = unsafe extern "system" fn(i32) -> bool;

/// The game's own functions for these two questions.
static ANSWERS: OnceLock<(IsUnlocked, IsBeaten)> = OnceLock::new();
/// Where the game keeps the pointer to its tables.
static REPOSITORY: OnceLock<u64> = OnceLock::new();
/// The list's window, the last time it opened, and its class.
static WINDOW: Mutex<Option<(u64, u64)>> = Mutex::new(None);

pub fn prepare(game: &Game) {
    if let Some((unlocked, beaten)) = game.function(IS_UNLOCKED).zip(game.function(IS_BEATEN)) {
        // SAFETY: each pattern identified one place, inside the game's code, with these parameters.
        let answers = unsafe {
            (
                std::mem::transmute::<*const (), IsUnlocked>(unlocked as _),
                std::mem::transmute::<*const (), IsBeaten>(beaten as _),
            )
        };
        let _ = ANSWERS.set(answers);
    }
}

/// Finds the game's tables once they are there.
pub fn poll(game: &Game) {
    if REPOSITORY.get().is_none()
        && let Some(slot) = ["CSRegulationManager", "SoloParamRepository"]
            .iter()
            .find_map(|name| game.slot(name))
    {
        let _ = REPOSITORY.set(slot);
    }
}

/// The list has just opened. Runs on the game's thread. Returns the classes of its entries.
pub fn opened(module: &GameModule, window: u64) -> BTreeSet<u64> {
    *WINDOW.lock().unwrap_or_else(PoisonError::into_inner) = Process.ptr(window).map(|class| (window, class));
    // Read anew, in case the game has replaced its tables since the mod changed them.
    let tables = REPOSITORY
        .get()
        .and_then(|slot| Tables::read(&Process, Process.ptr(*slot)?));
    let rows = tables.and_then(|t| t.rows(&Process, "UnlockParam_NpAcArena"));
    for (id, row) in rows.unwrap_or_default() {
        /// How the game numbers that table among those with conditions.
        const OPPONENTS: u8 = 3;
        // SAFETY: both only read, and the game asks them on this thread as well.
        let answers = ANSWERS
            .get()
            .map(|(unlocked, beaten)| unsafe { (unlocked(OPPONENTS, id as i32), beaten(id as i32)) });
        log!(
            "ARENA: opponent {id}: condition {:?}, unlocked and beaten: {answers:?}",
            Unlock::read(&Process, row)
        );
    }
    log_list(module)
}

/// Logs the list's entries and which one is selected, if its window is still there. Returns the classes of the entries.
pub fn log_list(module: &GameModule) -> BTreeSet<u64> {
    /// In the window: the widget that holds the rows, and the entries behind them.
    const ROWS: u64 = 0x4F0;
    const ENTRIES: u64 = 0xCE0;
    const MOST: u64 = 50;
    let window = *WINDOW.lock().unwrap_or_else(PoisonError::into_inner);
    let Some((window, _)) = window.filter(|(window, class)| Process.ptr(*window) == Some(*class)) else {
        return BTreeSet::new();
    };
    log!("ARENA: rows of the list: {}", words(window + ROWS, 0x180));
    let Some((first, end)) = Process.u64(window + ENTRIES).zip(Process.u64(window + ENTRIES + 8)) else {
        return BTreeSet::new();
    };
    let count = (end.saturating_sub(first) / 8).min(MOST);
    let entries = (0..count).filter_map(|i| Process.ptr(first + 8 * i));
    let classes = entries.map(|entry| {
        log!("ARENA: entry {}: {}", describe(module, entry), words(entry, 0x80));
        Process.ptr(entry)
    });
    classes.flatten().collect()
}

/// The 32-bit values there, in hex.
fn words(at: u64, size: usize) -> String {
    let bytes = Process.bytes(at, size).unwrap_or_default();
    let words = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|w| format!("{:x}", u32::from_le_bytes(*w)));
    words.collect::<Vec<_>>().join(" ")
}
