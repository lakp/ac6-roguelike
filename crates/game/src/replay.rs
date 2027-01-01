//! Adds missions to the list of those to replay, for testing.
//!
//! The game lists the missions that have a rank in the save. The others are added just before the menu makes its rows,
//! so the save stays as it is.

use crate::hook;
use crate::process::Process;
use ac6rl_core::memory::Memory;
use std::sync::OnceLock;

/// `void* (void*, void*, Model** model)`. Opens the menu with a list of missions.
type OpenMenu = unsafe extern "system" fn(u64, u64, *const u64) -> u64;
/// `void (List*, u64 more)`. Makes room for more items in a list of numbers with four bytes each.
type Grow = unsafe extern "system" fn(*mut List, u64);

/// A list of the game's: rows of `MissionParam`.
#[repr(C)]
struct List {
    allocator: u64,
    first: *mut i32,
    end: *mut i32,
    room: *mut i32,
}

static FUNCTIONS: OnceLock<(OpenMenu, Grow)> = OnceLock::new();
static MISSIONS: OnceLock<Vec<i32>> = OnceLock::new();

/// Has the list show what `show` is given, once it is.
///
/// # Safety
/// The addresses must be those of the functions described above.
pub unsafe fn open_list(open_menu: u64, grow: u64) -> Result<(), String> {
    // SAFETY: the caller vouches for the address.
    let grow = unsafe { std::mem::transmute::<*const (), Grow>(grow as _) };
    let prepare = |original| {
        // SAFETY: the original has this signature.
        let original = unsafe { std::mem::transmute::<*const (), OpenMenu>(original) };
        let _ = FUNCTIONS.set((original, grow));
    };
    // SAFETY: the caller vouches for the address.
    unsafe { hook::install(open_menu, replacement as *const (), prepare) }
}

/// Sets the missions to show, in this order. They are to include every one that can have a rank.
pub fn show(rows: Vec<i32>) {
    let _ = MISSIONS.set(rows);
}

unsafe extern "system" fn replacement(a: u64, b: u64, model: *const u64) -> u64 {
    let Some((open_menu, grow)) = FUNCTIONS.get() else {
        return 0;
    };
    // SAFETY: forwards the game's own arguments. The model is the menu's, which has no rows yet.
    unsafe {
        if let Some(missions) = MISSIONS.get() {
            fill(*model, missions, *grow);
        }
        open_menu(a, b, model)
    }
}

/// Makes the model's list hold these missions. Lists of other kinds stay.
///
/// # Safety
/// `model` must be that of such a menu, on the game's thread.
unsafe fn fill(model: u64, missions: &[i32], grow: Grow) {
    /// In the model: its list, and whether that is of missions to replay, to play next, or for training.
    const LIST: u64 = 0x18;
    const KIND: u64 = 0x48;
    const REPLAY: u8 = 1;
    if Process.bytes(model + KIND, 1) != Some(vec![REPLAY]) {
        return;
    }
    let list = (model + LIST) as *mut List;
    // SAFETY: the caller vouches for the model. `grow` leaves room for as many more as it is asked for.
    unsafe {
        let before = (*list).end.offset_from((*list).first) as usize;
        grow(list, missions.len().saturating_sub(before) as u64);
        std::ptr::copy_nonoverlapping(missions.as_ptr(), (*list).first, missions.len());
        (*list).end = (*list).first.add(missions.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Moves the items to new memory, as the game does.
    unsafe extern "system" fn grow(list: *mut List, more: u64) {
        // SAFETY: only used with the lists below.
        unsafe {
            let count = (*list).end.offset_from((*list).first) as usize;
            let new = Vec::leak(vec![0; count + more as usize]);
            std::ptr::copy_nonoverlapping((*list).first, new.as_mut_ptr(), count);
            let range = new.as_mut_ptr_range();
            ((*list).first, (*list).end, (*list).room) = (range.start, range.start.add(count), range.end);
        }
    }

    /// What a model of this kind shows, once these missions were to be added.
    fn shown(kind: u64, mut rows: Vec<i32>, missions: &[i32]) -> Vec<i32> {
        let range = rows.as_mut_ptr_range();
        let mut model = [0_u64; 10];
        model[4] = range.start as u64;
        model[5] = range.end as u64;
        model[6] = range.end as u64;
        model[9] = kind;
        let at = model.as_mut_ptr();
        // SAFETY: the model is as the functions expect.
        unsafe {
            fill(at as u64, missions, grow);
            let list = &*at.add(3).cast::<List>();
            std::slice::from_raw_parts(list.first, list.end.offset_from(list.first) as usize).to_vec()
        }
    }

    #[test]
    fn missing_missions_are_added_in_order() {
        let all = [2010, 7970, 6020];
        assert_eq!(shown(1, vec![2010, 6020], &all), all);
        assert_eq!(shown(1, vec![], &all), all);
        assert_eq!(shown(1, all.to_vec(), &all), all);
    }

    #[test]
    fn other_lists_stay() {
        for kind in [0, 2] {
            assert_eq!(shown(kind, vec![7970], &[2010, 7970]), [7970]);
        }
    }
}
