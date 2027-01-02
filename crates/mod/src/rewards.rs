//! Replaces the parts in chests and those for Loghunt and the arena with random ones.

use crate::award::{Award, random};
use crate::{detail, log};
use ac6rl_core::config::Rewards;
use ac6rl_core::flags;
use ac6rl_core::inventory::Inventory;
use ac6rl_core::item::ItemId;
use ac6rl_core::ledger::{Ledger, gifts_for};
use ac6rl_core::loghunt::{Reached, Sources};
use ac6rl_core::memory::Memory;
use ac6rl_core::pool;
use ac6rl_game::chest::{self, After};
use ac6rl_game::loghunt::{self, Changes, Functions};
use ac6rl_game::popup;
use ac6rl_game::process::Process;
use std::cell::LazyCell;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The chest and Loghunt functions of the game work with it too, on the game's thread.
static LEDGER: Mutex<Ledger> = Mutex::new(Ledger::new());

/// What the player has still to get. Must not be held while the game's own functions run.
pub fn ledger() -> MutexGuard<'static, Ledger> {
    LEDGER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Gives random parts.
#[derive(Clone, Copy, Debug)]
pub struct Giver {
    pub award: Award,
    /// Where the game keeps the pointer to `GameDataMan`.
    pub game_data: u64,
    pub rewards: Rewards,
}

impl Giver {
    /// Adds parts the player does not own. Their popups show in the garage. Stops when there are none left. `why` is for
    /// the log.
    pub fn give(&self, why: &str, parts: u32) {
        for part in self.add(why, parts) {
            popup::announce(part);
        }
    }

    /// Adds one of the two VE-60SNA, if the player has neither.
    pub fn give_needle(&self) {
        const WHY: &str = "REWARD before the Ice Worm";
        let needle = self
            .inventory(WHY)
            .and_then(|i| pool::draw_needle(|p| i.items.contains_key(&p), random()));
        if let Some(part) = needle {
            self.award.give_part(WHY, part);
        }
    }

    /// The same as `give` without popups. Returns the parts.
    fn add(&self, why: &str, parts: u32) -> Vec<ItemId> {
        let mut added = Vec::new();
        let Some(inventory) = self.inventory(why) else {
            return added;
        };
        for _ in 0..parts {
            let Some(part) = self.draw(&inventory, &added) else {
                log!("{why}: no part left that the player does not own");
                break;
            };
            self.award.add(why, part);
            added.push(part);
        }
        added
    }

    /// A part that is neither in the inventory nor among those drawn since.
    fn draw(&self, inventory: &Inventory, drawn: &[ItemId]) -> Option<ItemId> {
        let owned = |p| inventory.items.contains_key(&p) || drawn.contains(&p);
        pool::draw(owned, &self.rewards.balance, random)
    }

    /// Without it, no part is given: it might be one that the player owns.
    fn inventory(&self, why: &str) -> Option<Inventory> {
        let inventory = Process.ptr(self.game_data).and_then(|g| Inventory::read(&Process, g));
        if inventory.is_none() {
            log!("ERROR: {why}: no part is given, the inventory cannot be read");
        }
        inventory
    }

    /// # Safety
    /// `address` must be that of the function that hands out what a chest holds.
    pub unsafe fn replace_chests(self, address: u64) -> Result<(), String> {
        let change = move |lot: &ac6rl_core::chest::Lot| {
            let items: Vec<_> = lot.entries().iter().map(|e| ItemId(e.item).to_string()).collect();
            detail!("CHEST holds [{}]", items.join(", "));
            // Most chests hold no part, and need no inventory.
            let inventory = LazyCell::new(|| self.inventory("CHEST"));
            let new = lot.replace(self.rewards.parts_per_chest, |drawn| {
                self.draw(LazyCell::force(&inventory).as_ref()?, drawn)
            })?;
            for part in &new.removed {
                log!("CHEST: {part} BLOCKED");
            }
            for part in &new.added {
                log!("CHEST: gives {part} instead");
            }
            ledger().opened_chest(&new.added);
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
    /// The addresses must be those of the functions that `Functions` describes. `flags` must be where
    /// the game keeps the pointer to `EventFlagMan`.
    pub unsafe fn replace_loghunt(self, functions: Functions, flags: u64) -> Result<(), String> {
        let give = move |reached: &[Reached]| {
            let is_set = |flag| {
                let (address, mask) = flags::locate(&Process, Process.ptr(flags)?, flag)?;
                Some(Process.u8(address)? & mask != 0)
            };
            let due = ledger().during_results(reached, is_set);
            let names: Vec<_> = reached.iter().map(|r| r.part.to_string()).collect();
            detail!(
                "LOGHUNT results: {} reward(s) due, reached: [{}]",
                due.len(),
                names.join(", ")
            );
            for (reward, part) in &due {
                log!("LOGHUNT {part} BLOCKED, due for {reward}");
            }
            let due: Vec<_> = due.into_iter().map(|d| d.0).collect();
            let gifts = gifts_for(&self.rewards, &due).into_iter();
            gifts.flat_map(|(why, parts)| self.add(why, parts)).collect()
        };
        let unlisted = |parts: &[ItemId]| {
            for part in parts {
                log!("LOGHUNT: the results screen has no room for {part}");
                popup::announce(*part);
            }
        };
        let changes = Changes {
            is_replaced: pool::is_replaced,
            give: Box::new(give),
            unlisted,
        };
        // SAFETY: the caller vouches for the addresses.
        unsafe { loghunt::replace(functions, changes) }?;
        LOGHUNT_REPLACED.store(true, Relaxed);
        Ok(())
    }
}

static LOGHUNT_REPLACED: AtomicBool = AtomicBool::new(false);

/// Has to be called once the game has loaded its tables. Without this, or if the game gives these rewards itself, none
/// is ever owed.
pub fn set_sources(sources: Sources) {
    if LOGHUNT_REPLACED.load(Relaxed) {
        ledger().set_sources(sources);
    }
}
