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
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The chest and Loghunt functions of the game work with it too, on the game's thread.
static LEDGER: Mutex<Ledger> = Mutex::new(Ledger::new());

/// What the player has still to get. Must not be held while the game's own functions run.
pub fn ledger() -> MutexGuard<'static, Ledger> {
    LEDGER.lock().unwrap_or_else(PoisonError::into_inner)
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
            .give_random(why, &self.inventory(), &self.rewards.balance, parts);
    }

    /// # Safety
    /// `address` must be that of the function that hands out what a chest holds.
    pub unsafe fn replace_chests(self, address: u64) -> Result<(), String> {
        let change = move |lot: &ac6rl_core::chest::Lot| {
            let items: Vec<_> = lot.entries().iter().map(|e| ItemId(e.item).to_string()).collect();
            detail!("CHEST holds [{}]", items.join(", "));
            let inventory = self.inventory();
            let owned = |p, drawn: &[ItemId]| inventory.items.contains_key(&p) || drawn.contains(&p);
            let new = lot.replace(self.rewards.parts_per_chest, |drawn| {
                pool::draw(|p| owned(p, drawn), &self.rewards.balance, random)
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
            let balance = &self.rewards.balance;
            let gifts = gifts_for(&self.rewards, &due).into_iter();
            gifts
                .flat_map(|(why, parts)| self.award.add_random(why, &self.inventory(), balance, parts))
                .collect()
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
