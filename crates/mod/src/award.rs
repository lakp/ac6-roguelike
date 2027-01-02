//! Gives the player parts.

use crate::log;
use ac6rl_core::inventory::Inventory;
use ac6rl_core::item::ItemId;
use ac6rl_core::pool::{self, Balance};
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
    /// Adds random parts the player does not own. Their popups show in the garage. Stops when there are none left.
    /// `why` is for the log.
    pub fn give_random(self, why: &str, inventory: &Inventory, balance: &Balance, parts: u32) {
        for part in self.add_random(why, inventory, balance, parts) {
            popup::announce(part);
        }
    }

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

    /// The same as `give_random` without popups. Returns the parts.
    pub fn add_random(self, why: &str, inventory: &Inventory, balance: &Balance, parts: u32) -> Vec<ItemId> {
        let mut added = Vec::new();
        for _ in 0..parts {
            let owned = |p| inventory.items.contains_key(&p) || added.contains(&p);
            let Some(part) = pool::draw(owned, balance, random) else {
                log!("{why}: no part left that the player does not own");
                break;
            };
            self.add(why, part);
            added.push(part);
        }
        added
    }
}
