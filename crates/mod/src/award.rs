//! Gives the player a part.

use crate::log;
use ac6rl_core::item::ItemId;
use ac6rl_game::grants;
use ac6rl_game::popup;
use std::hash::{BuildHasher, Hasher, RandomState};

/// A random number.
pub fn random() -> u64 {
    // Each `RandomState` has different keys.
    RandomState::new().build_hasher().finish()
}

/// Awards parts, with the game's function at this address.
#[derive(Clone, Copy, Debug)]
pub struct Award(pub u64);

impl Award {
    /// Adds this part, with a popup in the garage.
    pub fn give_part(self, why: &str, part: ItemId) {
        self.add(why, part);
        popup::announce(part);
    }

    /// Adds this part without a popup.
    pub fn add(self, why: &str, part: ItemId) {
        log!("{why}: adding {part}");
        // SAFETY: the caller found it by its code, and the player is where it works.
        unsafe { grants::give(self.0, part) };
    }
}
