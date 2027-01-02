//! Lets the player fight any opponent in the arena's list that is unlocked.
//!
//! The game only lets them fight those they have beaten and the first one they have not. The list's window holds that
//! one, so it is enough to put the selected opponent there. The save, and who counts as beaten, stay as they are.

use crate::hook::{Function, Slot};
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

static SHOW: Slot<Show, Selected> = Slot::new();
/// Helps the other one, and does nothing without it: who cannot be fought is not to look as if they could.
static LOOK: Slot<Look> = Slot::new();

/// Opens the whole list.
///
/// # Safety
/// The addresses must be those of the functions described above.
pub unsafe fn open_list(functions: Functions) -> Result<(), String> {
    // SAFETY: the caller vouches for the addresses.
    unsafe {
        LOOK.install(functions.look, look_replacement, ())?;
        SHOW.install(functions.show, show_replacement, Selected::at(functions.selected as _))
    }
}

unsafe extern "system" fn show_replacement(window: u64) {
    let Some(hook) = SHOW.get() else { return };
    // SAFETY: forwards the game's own argument, which is good for the other function as well.
    unsafe {
        (hook.original)(window);
        offer_selected(window, hook.state);
    }
}

unsafe extern "system" fn look_replacement(row: u64, out: *mut u64) -> *mut u64 {
    let Some(hook) = LOOK.get() else { return out };
    // SAFETY: forwards the game's own arguments. The original has just written to `out`.
    unsafe {
        let result = (hook.original)(row, out);
        if *out == LATER && SHOW.is_installed() {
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
    if entry == 0 {
        return;
    }
    // SAFETY: the window's own. It takes over the use that was counted above.
    let old = unsafe { AtomicU64::from_ptr((window + NEXT_OPPONENT) as *mut u64) }.swap(entry, SeqCst);
    if old != 0 {
        // SAFETY: the window counted as a user of it until now. The list is another one, so it is not the last.
        unsafe { AtomicI32::from_ptr((old + USERS) as *mut i32) }.fetch_sub(1, SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::Process;
    use ac6rl_core::memory::Memory;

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

    #[inline(never)]
    unsafe extern "system" fn show(window: u64) {
        std::hint::black_box(window);
    }

    #[inline(never)]
    unsafe extern "system" fn look(_: u64, out: *mut u64) -> *mut u64 {
        // SAFETY: only used with the number below.
        unsafe { out.write_volatile(LATER) };
        out
    }

    #[test]
    fn opponents_look_open_only_if_they_are() {
        let look = std::hint::black_box(look as Look);
        let looks = || {
            let mut out = 0;
            // SAFETY: the stand-in.
            unsafe { look(0, &mut out) };
            out
        };
        let functions = Functions {
            show: 8,
            selected: selected as *const () as u64,
            look: look as *const () as u64,
        };
        // SAFETY: stand-ins, and an address where nothing is, which is refused.
        unsafe {
            assert!(open_list(functions).is_err());
            assert!(LOOK.is_installed() && !SHOW.is_installed());
            assert_eq!(looks(), LATER, "as in the unmodded game");
            SHOW.install(show as *const () as u64, show_replacement, selected)
                .unwrap();
        }
        assert_eq!(looks(), NEXT);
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
