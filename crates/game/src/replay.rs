//! Fills the list of missions to replay, for testing.
//!
//! The game makes that list from its record of the missions. It gets another record here, in which every mission is
//! cleared. The save's own record stays as it is.

use crate::hook;
use std::sync::OnceLock;

/// `List* (const Record*, List* out)`. Makes the list of missions to replay.
type MakeList = unsafe extern "system" fn(*const Record, u64) -> u64;

/// `CSMissionFlagMan`.
#[repr(C)]
struct Record {
    missions: *const Mission,
    count: u32,
    offered: u32,
}

/// What the game knows about one mission.
#[repr(C)]
struct Mission {
    marks: u8,
    row: i32,
}

/// The marks of a cleared mission: it was offered, cleared, and seen in the list.
const CLEARED: u8 = 1 | 1 << 1 | 1 << 4;

static MAKE_LIST: OnceLock<MakeList> = OnceLock::new();
static MISSIONS: OnceLock<Vec<Mission>> = OnceLock::new();

/// Has the list show what `show` is given, once it is.
///
/// # Safety
/// `make_list` must be the address of the function described above.
pub unsafe fn open_list(make_list: u64) -> Result<(), String> {
    let prepare = |original| {
        // SAFETY: the original has this signature.
        let original = unsafe { std::mem::transmute::<*const (), MakeList>(original) };
        let _ = MAKE_LIST.set(original);
    };
    // SAFETY: the caller vouches for the address.
    unsafe { hook::install(make_list, replacement as *const (), prepare) }
}

/// Sets the missions to show, as rows of `MissionParam`. Only the first call with any counts, and returns true.
pub fn show(rows: &[i32]) -> bool {
    let missions = rows.iter().map(|&row| Mission { marks: CLEARED, row });
    !rows.is_empty() && MISSIONS.set(missions.collect()).is_ok()
}

unsafe extern "system" fn replacement(record: *const Record, out: u64) -> u64 {
    let Some(make_list) = MAKE_LIST.get() else { return out };
    let all = MISSIONS.get().map(|missions| Record {
        missions: missions.as_ptr(),
        count: missions.len() as u32,
        offered: 0,
    });
    // SAFETY: forwards the game's own arguments. The function only reads the record, and keeps nothing of it.
    unsafe { make_list(all.as_ref().map_or(record, std::ptr::from_ref), out) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Adds up the rows of the cleared missions.
    unsafe extern "system" fn make_list(record: *const Record, out: u64) -> u64 {
        // SAFETY: only used with the records below.
        let missions = unsafe { std::slice::from_raw_parts((*record).missions, (*record).count as usize) };
        let cleared = missions.iter().filter(|m| m.marks & 2 != 0);
        out + cleared.map(|m| m.row as u64).sum::<u64>()
    }

    #[test]
    fn every_mission_is_shown_once_they_are_known() {
        let save = [(3, 2010), (1, 2020)].map(|(marks, row)| Mission { marks, row });
        let record = Record {
            missions: save.as_ptr(),
            count: 2,
            offered: 0,
        };
        let _ = MAKE_LIST.set(make_list);
        // SAFETY: the record is as the function expects.
        let list = || unsafe { replacement(&record, 1) };
        assert_eq!(list(), 2011, "the save's own");
        assert!(!show(&[]));
        assert_eq!(list(), 2011);
        assert!(show(&[2010, 2020, 6020]));
        assert_eq!(list(), 1 + 2010 + 2020 + 6020);
        assert!(!show(&[1]));
        assert_eq!(save[1].marks, 1);
    }
}
