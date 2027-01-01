//! Opens photo mode when the pause menu was kept from opening.

use crate::{detail, log};
use ac6rl_core::memory::Memory;
use ac6rl_core::photo::{Flags, PhotoMode, Step};
use ac6rl_game::locate;
use ac6rl_game::popup;
use ac6rl_game::process::Process;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

static FLAGS: OnceLock<Flags> = OnceLock::new();
static STATE: Mutex<PhotoMode> = Mutex::new(PhotoMode::new());

pub fn prepare(flags: Flags) {
    let _ = FLAGS.set(flags);
}

/// Address of the pointer to the game's object for photo mode.
pub fn slot() -> Option<u64> {
    locate::singletons().get("CSPhotoModeMan").copied()
}

/// The pause button was pressed. Only on the game's thread.
pub fn open() {
    let Some((flags, slot)) = FLAGS.get().copied().zip(slot()) else {
        return;
    };
    let now = Instant::now();
    if STATE.lock().unwrap_or_else(PoisonError::into_inner).press(now) {
        follow(flags, slot);
    }
}

/// Goes on after the next window has run.
fn follow(flags: Flags, slot: u64) {
    let _ = popup::on_game_thread(Box::new(move || step(flags, slot)));
}

fn step(flags: Flags, slot: u64) {
    let manager = Process.ptr(slot);
    let is_set = |flag| manager.and_then(|m| Process.u8(m + flag)).is_some_and(|b| b != 0);
    let set = |value| {
        // SAFETY: the game's own flag, which its code sets and clears in the same way.
        manager.is_some_and(|m| unsafe { Process.write(m + flags.wanted, &[value]) })
    };
    let next = STATE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .update(is_set(flags.open), Instant::now());
    match next {
        Step::Wait => {}
        Step::Ask => {
            if !set(1) {
                log!("ERROR: photo mode cannot be asked for");
            }
        }
        Step::Opened(after) => detail!("PHOTO MODE: open, {} ms after the button", after.as_millis()),
        Step::Closed(after) => return detail!("PHOTO MODE: closed after {} ms", after.as_millis()),
        Step::Refused => {
            // It must not open later, out of nowhere.
            let ignored = is_set(flags.wanted) && set(0);
            let why = if ignored {
                "did not look at the flag"
            } else {
                "does not allow it now"
            };
            return log!("PHOTO MODE: not opened, the game {why}");
        }
    }
    follow(flags, slot);
}
