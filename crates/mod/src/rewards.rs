//! Replaces the parts in chests and those for Loghunt and the arena with random ones.

use crate::award::{Award, random};
use crate::{detail, log};
use ac6rl_core::config::Rewards;
use ac6rl_core::flags::{self, Snapshot};
use ac6rl_core::inventory::Inventory;
use ac6rl_core::item::ItemId;
use ac6rl_core::loghunt::{Given, Reached, Reward, Sources};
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
            detail!("CHEST holds [{}]", items.join(", "));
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
            let none = Sources::default();
            let sources = SOURCES.get().unwrap_or(&none);
            let due = given().during_results(sources, reached, is_set);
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
            let odds = &self.rewards.odds;
            let gifts = parts_for(&self.rewards, &due).into_iter();
            gifts
                .flat_map(|(why, parts)| self.award.add_random(why, &self.inventory(), odds, parts))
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

/// Number of random parts for these rewards, with a name for each kind of reward.
pub fn parts_for(settings: &Rewards, rewards: &[Reward]) -> Vec<(&'static str, u32)> {
    let parts = |each: u32, arena: bool| {
        let of_kind = rewards.iter().filter(|r| matches!(r, Reward::Arena(_)) == arena);
        each.saturating_mul(u32::try_from(of_kind.count()).unwrap_or(u32::MAX))
    };
    let mut kinds = vec![
        ("LOGHUNT", parts(settings.parts_per_loghunt_reward, false)),
        ("ARENA", parts(settings.parts_per_arena_reward, true)),
    ];
    kinds.retain(|k| k.1 > 0);
    kinds
}

/// The Loghunt and arena rewards given since the save was loaded.
static GIVEN: Mutex<Given> = Mutex::new(Given::new());
static SOURCES: OnceLock<Sources> = OnceLock::new();
static LOGHUNT_REPLACED: AtomicBool = AtomicBool::new(false);

fn given() -> MutexGuard<'static, Given> {
    GIVEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Has to be called once the game has loaded its tables.
pub fn set_sources(sources: Sources) {
    let _ = SOURCES.set(sources);
}

/// The player is at the title screen, and may load another save.
pub fn forget_save() {
    take_unshown();
    given().forget();
}

/// The rewards for a Loghunt rank reached or an arena opponent beaten that no results screen showed,
/// so that they are still to be given.
pub fn without_results(old: &Snapshot, now: &Snapshot) -> Vec<Reward> {
    let Some(sources) = SOURCES.get().filter(|_| LOGHUNT_REPLACED.load(Relaxed)) else {
        return Vec::new();
    };
    let new = given().without_results(sources, old, now);
    for reward in &new {
        log!("LOGHUNT: the reward for {reward} came without a results screen");
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_reward_has_its_own_number_of_parts() {
        let settings = Rewards {
            parts_per_loghunt_reward: 2,
            parts_per_arena_reward: 3,
            ..Rewards::default()
        };
        let rewards = [Reward::Rank(1), Reward::Arena(128), Reward::Part(ItemId(1))];
        assert_eq!(parts_for(&settings, &rewards), [("LOGHUNT", 4), ("ARENA", 3)]);
        assert_eq!(parts_for(&settings, &rewards[1..2]), [("ARENA", 3)]);
        assert_eq!(parts_for(&settings, &[]), []);
        let none = Rewards {
            parts_per_arena_reward: 0,
            ..settings
        };
        assert_eq!(parts_for(&none, &rewards[1..2]), []);
    }
}
