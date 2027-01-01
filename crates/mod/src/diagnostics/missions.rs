//! Records what puts a mission in the list of missions to replay.

use super::arena::words;
use crate::log;
use ac6rl_core::memory::Memory;
use ac6rl_game::process::Process;

/// The window with the missions to replay. The one for the next mission is of the same class.
pub const LIST: &str = "02_FreeMission_Top";
/// What makes such a window, where it is on 1.09.1. Its users include the code that picks the missions.
pub const MAKE_LIST: u64 = 0x102_8AD0;

/// Code of that window.
pub fn code() -> impl Iterator<Item = u64> {
    (0x102_6000..0x102_D000).step_by(0x40)
}

/// Logs every list that the window holds. Runs on the game's thread.
pub fn opened(window: u64) {
    const SIZE: u64 = 0x1800;
    const LONGEST: u64 = 0x800;
    for at in (0..SIZE).step_by(8) {
        // A list is three pointers: to its first item, to the end of the last one, and to the end of its memory.
        let pointer = |i: u64| Process.ptr(window + at + 8 * i);
        let Some(((first, end), room)) = pointer(0).zip(pointer(1)).zip(pointer(2)) else {
            continue;
        };
        if first < end && end <= room && end - first <= LONGEST && (end - first).is_multiple_of(4) {
            log!("REPLAY: +{at:#x} holds {}", words(first, (end - first) as usize));
            for item in (first..end).step_by(8).filter_map(|i| Process.ptr(i)) {
                log!("REPLAY:   {item:x}: {}", words(item, 0x40));
            }
        }
    }
}
