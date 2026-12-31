//! Replaces the parts in chests and those for Loghunt with random ones.

use crate::debug::{Award, random};
use crate::log;
use ac6rl_core::config::Rewards;
use ac6rl_core::inventory::Inventory;
use ac6rl_core::item::ItemId;
use ac6rl_core::memory::Memory;
use ac6rl_core::pool;
use ac6rl_game::chest::{self, After};
use ac6rl_game::grants::{self, Grant};
use ac6rl_game::process::Process;
use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

/// Parts from chests for which the results screen has not shown the large popup.
static UNSHOWN: Mutex<Vec<ItemId>> = Mutex::new(Vec::new());

pub fn take_unshown() -> Vec<ItemId> {
    std::mem::take(&mut *UNSHOWN.lock().unwrap_or_else(PoisonError::into_inner))
}

/// What handing out parts takes.
#[derive(Clone, Copy, Debug)]
pub struct Giver {
    pub award: Award,
    /// Where the game keeps the pointer to `GameDataMan`.
    pub game_data: u64,
    pub rewards: Rewards,
}

impl Giver {
    fn inventory(&self) -> Inventory {
        let inventory = Process.ptr(self.game_data).and_then(|g| Inventory::read(&Process, g));
        inventory.unwrap_or_else(|| {
            log!("ERROR: the inventory cannot be read, a part may come twice");
            Inventory::default()
        })
    }

    fn give(&self, why: &str, parts: u32) {
        self.award
            .give_random(why, &self.inventory(), &self.rewards.odds, parts);
    }

    /// # Safety
    /// `address` must be that of the function that hands out what a chest holds.
    pub unsafe fn replace_chests(self, address: u64) -> Result<(), String> {
        let change = move |lot: &ac6rl_core::chest::Lot| {
            let items: Vec<_> = lot.entries().iter().map(|e| ItemId(e.item).to_string()).collect();
            log!("CHEST holds [{}]", items.join(", "));
            let inventory = self.inventory();
            let owned = |p, drawn: &[ItemId]| inventory.items.contains_key(&p) || drawn.contains(&p);
            let new = lot.replace(self.rewards.parts_per_chest, |drawn| {
                pool::draw(|p| owned(p, drawn), &self.rewards.odds, random)
            })?;
            for part in &new.removed {
                log!("CHEST: {part} BLOCKED");
            }
            for part in &new.added {
                log!("CHEST: gives {part} instead");
            }
            UNSHOWN
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend(&new.added);
            let after: After = Box::new(move || {
                if new.left > 0 {
                    self.give("CHEST", new.left);
                }
            });
            Some((new.lot, after))
        };
        // SAFETY: the caller vouches for the address.
        unsafe { chest::change_lots(address, Box::new(change)) }
    }

    /// # Safety
    /// `address` must be that of the function that gives a Loghunt reward.
    pub unsafe fn replace_loghunt(self, address: u64) -> Result<(), String> {
        // How the game knows that it gave a reward is not known, so give each only once.
        let given = Mutex::new(BTreeSet::new());
        let allow = move |item| {
            if !pool::is_replaced(item) {
                log!("LOGHUNT {item}: allowed");
                return true;
            }
            let new = given.lock().unwrap_or_else(PoisonError::into_inner).insert(item);
            if new {
                log!("LOGHUNT {item}: BLOCKED");
                self.give("LOGHUNT", self.rewards.parts_per_loghunt_reward);
            } else {
                log!("LOGHUNT {item}: BLOCKED again, already replaced in this session");
            }
            false
        };
        // SAFETY: the caller vouches for the address.
        unsafe { grants::filter(Grant::Loghunt, address, Box::new(allow)) }
    }
}
