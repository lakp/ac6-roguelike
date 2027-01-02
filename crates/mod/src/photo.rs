//! Opens photo mode when the pause menu was kept from opening.

use crate::{detail, game, log};
use ac6rl_core::memory::Memory;
use ac6rl_core::photo::{Flags, PhotoMode, Step};
use ac6rl_core::sync::lock;
use ac6rl_game::game_thread;
use ac6rl_game::process::Process;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Name of the game's object for photo mode.
pub const MANAGER: &str = "CSPhotoModeMan";

#[derive(Clone, Debug)]
pub struct Photo {
    flags: Flags,
    mode: Arc<Mutex<PhotoMode>>,
}

impl Photo {
    pub fn new(flags: Flags) -> Self {
        let mode = Arc::default();
        Self { flags, mode }
    }

    /// The pause button was pressed. Only on the game's thread.
    pub fn open(&self) {
        if lock(&self.mode).press(Instant::now()) {
            self.follow();
        }
    }

    /// Goes on after the next window has run.
    fn follow(&self) {
        let photo = self.clone();
        game_thread::run(Box::new(move || photo.step()));
    }

    fn step(&self) {
        let manager = game::instance(&[MANAGER]);
        let is_set = |flag| manager.and_then(|m| Process.u8(m + flag)).is_some_and(|b| b != 0);
        let set = |value| {
            // SAFETY: the game's own flag, which its code sets and clears in the same way.
            manager.is_some_and(|m| unsafe { Process.write(m + self.flags.wanted, &[value]) })
        };
        let next = lock(&self.mode).update(is_set(self.flags.open), Instant::now());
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
                let ignored = is_set(self.flags.wanted) && set(0);
                let why = if ignored {
                    "did not look at the flag"
                } else {
                    "does not allow it now"
                };
                return log!("PHOTO MODE: not opened, the game {why}");
            }
        }
        self.follow();
    }
}
