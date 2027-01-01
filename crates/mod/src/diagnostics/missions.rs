//! Records the list of missions to replay, and what the save knows about each mission.

use crate::game::Game;
use crate::log;
use ac6rl_core::memory::Memory;
use ac6rl_game::process::Process;

/// The window with the missions to replay. The one for the next mission is of the same class.
pub const LIST: &str = "02_FreeMission_Top";

/// Code that makes the lists of missions and keeps the record of them, and the two conditions for changing it.
pub fn code() -> impl Iterator<Item = u64> {
    let record = (0x10D_3D00..0x10D_5400).chain(0xB8_F600..0xB8_FA00);
    record.chain(0xAF_7000..0xAF_7400).step_by(0x10)
}

/// Logs the missions that the window shows. Runs on the game's thread.
pub fn opened(window: u64) {
    /// In the window: what it shows. In that: the first of its missions, the end of them, and 1 if they are replays.
    const MODEL: u64 = 0x1DA0;
    const FIRST: u64 = 0x20;
    const END: u64 = 0x28;
    const KIND: u64 = 0x48;
    const MOST: u64 = 0x100;
    let model = Process.ptr(window + MODEL);
    let bounds = model.and_then(|m| Process.u64(m + FIRST).zip(Process.u64(m + END)));
    let Some((first, end)) = bounds.filter(|(first, end)| (0..=4 * MOST).contains(&end.wrapping_sub(*first))) else {
        log!("REPLAY: the window's list is not where it was expected");
        return;
    };
    let rows: Vec<_> = (first..end).step_by(4).filter_map(|at| Process.i32(at)).collect();
    let kind = model.and_then(|m| Process.bytes(m + KIND, 1));
    log!("REPLAY: {} missions shown, kind {kind:?}: {rows:?}", rows.len());
}

/// Logs the marks of every mission in the save's record, which are to stay as they are in a replay: 1 offered, 2 cleared, 16 seen in the list.
pub fn log_marks(game: &Game) {
    const MOST: u64 = 0x100;
    let record = game.instance(&["CSMissionFlagMan"], None);
    let Some((missions, count)) = record.and_then(|r| Process.ptr(r).zip(Process.i32(r + 8))) else {
        return;
    };
    let entries = (0..(count as u64).min(MOST)).filter_map(|i| {
        let at = missions + 8 * i;
        Process.i32(at + 4).filter(|row| *row != 0).zip(Process.bytes(at, 1))
    });
    let marks: Vec<_> = entries.map(|(row, marks)| format!("{row}:{}", marks[0])).collect();
    log!("REPLAY: marks in the save: {}", marks.join(" "));
}
