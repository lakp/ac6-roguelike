//! Replaces the parts in chests and those for Loghunt with random ones.

use crate::debug::{Award, random};
use crate::log;
use ac6rl_core::config::Rewards;
use ac6rl_core::flags::{self, Snapshot};
use ac6rl_core::inventory::Inventory;
use ac6rl_core::item::ItemId;
use ac6rl_core::loghunt::{Given, Ranks, Reached};
use ac6rl_core::memory::Memory;
use ac6rl_core::pool;
use ac6rl_game::chest::{self, After};
use ac6rl_game::loghunt::{self, Changes, Functions};
use ac6rl_game::popup;
use ac6rl_game::process::Process;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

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
    /// The addresses must be those of the functions that `Functions` describes. `flags` must be where
    /// the game keeps the pointer to `EventFlagMan`.
    pub unsafe fn replace_loghunt(self, functions: Functions, flags: u64) -> Result<(), String> {
        let give = move |reached: &[Reached]| {
            let is_set = |flag| {
                let (address, mask) = flags::locate(&Process, Process.ptr(flags)?, flag)?;
                Some(Process.u8(address)? & mask != 0)
            };
            let none = Ranks::default();
            let ranks = RANKS.get().unwrap_or(&none);
            let due = given().during_results(ranks, reached, is_set);
            let names: Vec<_> = reached.iter().map(|r| r.part.to_string()).collect();
            log!(
                "LOGHUNT results: {} reward(s) due, reached: [{}]",
                due.len(),
                names.join(", ")
            );
            for (reward, part) in &due {
                log!("LOGHUNT {part} BLOCKED, {reward:?}");
            }
            let parts = loghunt_parts(&self.rewards, due.len());
            self.award
                .add_random("LOGHUNT", &self.inventory(), &self.rewards.odds, parts)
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

/// Number of random parts for so many Loghunt rewards.
pub fn loghunt_parts(settings: &Rewards, rewards: usize) -> u32 {
    let rewards = u32::try_from(rewards).unwrap_or(u32::MAX);
    settings.parts_per_loghunt_reward.saturating_mul(rewards)
}

/// The Loghunt rewards given since the save was loaded.
static GIVEN: Mutex<Given> = Mutex::new(Given::new());
static RANKS: OnceLock<Ranks> = OnceLock::new();
static LOGHUNT_REPLACED: AtomicBool = AtomicBool::new(false);

fn given() -> MutexGuard<'static, Given> {
    GIVEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Has to be called once the game has loaded its tables.
pub fn set_ranks(ranks: Ranks) {
    let _ = RANKS.set(ranks);
}

/// The player is at the title screen, and may load another save.
pub fn forget_save() {
    take_unshown();
    given().forget();
}

/// Number of Loghunt ranks that were reached in a mission without a results screen, so that their
/// rewards are still to be given.
pub fn ranks_without_results(old: &Snapshot, now: &Snapshot) -> usize {
    let Some(ranks) = RANKS.get().filter(|_| LOGHUNT_REPLACED.load(Relaxed)) else {
        return 0;
    };
    let new = given().without_results(ranks, old, now);
    for rank in &new {
        log!("LOGHUNT: rank {rank} came without a results screen");
    }
    new.len()
}
