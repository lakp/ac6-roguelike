//! Lets the player fight any opponent in the arena's list that is unlocked.
//!
//! The game only lets them fight those they have beaten and the first one they have not. The list's window holds that
//! one, so it is enough to put the selected opponent there. The save, and who counts as beaten, stay as they are.

use crate::hook;
use crate::process::Process;
use ac6rl_core::memory::Memory;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering::SeqCst};

/// `void (Window*)`. Shows the details of the selected opponent, once per frame.
type Show = unsafe extern "system" fn(u64);
/// `Entry** (Window*, Entry** out)`. Gets the selected opponent, and counts one more user of it. Null if there is none.
type Selected = unsafe extern "system" fn(u64, *mut u64) -> *mut u64;
/// `u64* (const Row*, u64* out)`. How an opponent looks in the list.
type Look = unsafe extern "system" fn(u64, *mut u64) -> *mut u64;

/// The one to fight next, and one that comes after that.
const NEXT: u64 = 1;
const LATER: u64 = 2;

/// The three functions described above.
#[derive(Clone, Copy)]
pub struct Functions {
    pub show: u64,
    pub selected: u64,
    pub look: u64,
}

static SHOW: OnceLock<(Show, Selected)> = OnceLock::new();
static LOOK: OnceLock<Look> = OnceLock::new();

/// Opens the whole list.
///
/// # Safety
/// The addresses must be those of the functions described above.
pub unsafe fn open_list(functions: Functions) -> Result<(), String> {
    // SAFETY: the caller vouches for the address.
    let selected = unsafe { std::mem::transmute::<*const (), Selected>(functions.selected as _) };
    let show = |original| {
        // SAFETY: the original has this signature.
        let original = unsafe { std::mem::transmute::<*const (), Show>(original) };
        let _ = SHOW.set((original, selected));
    };
    let look = |original| {
        // SAFETY: the same.
        let original = unsafe { std::mem::transmute::<*const (), Look>(original) };
        let _ = LOOK.set(original);
    };
    // SAFETY: the caller vouches for the addresses.
    unsafe {
        hook::install(functions.show, show_replacement as *const (), show)?;
        hook::install(functions.look, look_replacement as *const (), look)
    }
}

unsafe extern "system" fn show_replacement(window: u64) {
    let Some((show, selected)) = SHOW.get() else { return };
    // SAFETY: forwards the game's own argument, which is good for the other function as well.
    unsafe {
        show(window);
        offer_selected(window, *selected);
    }
}

unsafe extern "system" fn look_replacement(row: u64, out: *mut u64) -> *mut u64 {
    let Some(look) = LOOK.get() else { return out };
    // SAFETY: forwards the game's own arguments. The original has just written to `out`.
    unsafe {
        let result = look(row, out);
        if *out == LATER {
            *out = NEXT;
        }
        result
    }
}

/// Makes the selected opponent the one to fight next.
///
/// # Safety
/// `window` must be the list's, on the game's thread.
unsafe fn offer_selected(window: u64, selected: Selected) {
    /// In the window: the opponent to fight next.
    const NEXT_OPPONENT: u64 = 0xCF8;
    /// In an opponent's entry: the number of its users.
    const USERS: u64 = 0x8;
    let mut entry = 0;
    // SAFETY: the caller vouches for the window.
    unsafe { selected(window, &mut entry) };
    if entry == 0 || Process.u64(window + NEXT_OPPONENT).is_none() {
        return;
    }
    // SAFETY: just read, and the window's own. It takes over the use that was counted above.
    let old = unsafe { AtomicU64::from_ptr((window + NEXT_OPPONENT) as *mut u64) }.swap(entry, SeqCst);
    if old != 0 {
        // SAFETY: the window counted as a user of it until now. The list is another one, so it is not the last.
        unsafe { AtomicI32::from_ptr((old + USERS) as *mut i32) }.fetch_sub(1, SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window that starts with the selected entry, and entries with their number of users in the second place.
    unsafe extern "system" fn selected(window: u64, out: *mut u64) -> *mut u64 {
        // SAFETY: only used with the window below.
        unsafe {
            *out = *(window as *const u64);
            if *out != 0 {
                *((*out + 8) as *mut i32) += 1;
            }
        }
        out
    }

    #[test]
    fn the_selected_opponent_is_the_one_to_fight() {
        // Each is in the list, and the first is the one to fight next.
        let (mut first, mut other) = ([0_u64, 2], [0_u64, 1]);
        let at = |entry: &mut [u64; 2]| entry.as_mut_ptr() as u64;
        let (a, b) = (at(&mut first), at(&mut other));
        let users = |entry: u64| Process.u64(entry + 8).unwrap();
        let mut window = vec![0_u64; 0xD00 / 8];
        window[0xCF8 / 8] = a;
        let w = window.as_mut_ptr() as u64;
        // The selected one, and then the users of each.
        for (select, offered, expected) in [
            (0, a, (2, 1)),
            (a, a, (2, 1)),
            (b, b, (1, 2)),
            (b, b, (1, 2)),
            (a, a, (2, 1)),
        ] {
            // SAFETY: both are as the function expects.
            unsafe {
                *(w as *mut u64) = select;
                offer_selected(w, selected);
            }
            assert_eq!(Process.u64(w + 0xCF8), Some(offered));
            assert_eq!((users(a), users(b)), expected);
        }
    }
}
