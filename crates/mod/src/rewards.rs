//! Gives parts: random ones for missions and in place of those in chests and for Loghunt and the arena, and those of a
//! new start.

use crate::game::PlayerData;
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
use ac6rl_game::grants;
use ac6rl_game::loghunt::{self, Changes, Functions};
use ac6rl_game::popup;
use ac6rl_game::process::Process;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The chest and Loghunt functions of the game work with it too, on the game's thread.
static LEDGER: Mutex<Ledger> = Mutex::new(Ledger::new());

/// What the player has still to get. Must not be held while the game's own functions run.
pub fn ledger() -> MutexGuard<'static, Ledger> {
    LEDGER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A random number.
fn random() -> u64 {
    // Each `RandomState` has different keys.
    RandomState::new().build_hasher().finish()
}

/// Gives parts. Only on the game's thread, and while the player is in the garage or in a mission.
#[derive(Clone, Copy, Debug)]
pub struct Giver {
    /// Address of the game's function that adds an item.
    pub add_item: u64,
    pub player: PlayerData,
    pub rewards: Rewards,
}

impl Giver {
    /// Gives what the player has earned, for one mission at a time. If the next mission is the one that `needs_needle`
    /// and the player has no VE-60SNA, one takes the place of the first part. It all waits while the inventory cannot be
    /// read.
    pub fn settle(&self, needs_needle: bool) {
        let Some(mut inventory) = self.player.inventory() else {
            return;
        };
        let needle = pool::draw_needle(|p| inventory.items.contains_key(&p), random()).filter(|_| needs_needle);
        let gifts = ledger().take(&self.rewards, needle.is_some());
        if let Some(part) = needle {
            inventory.items.insert(part, 1);
            self.add("REWARD before the Ice Worm", part);
            popup::announce(part);
        }
        for (why, parts) in gifts {
            self.add_random(&mut inventory, why, parts)
                .into_iter()
                .for_each(popup::announce);
        }
    }

    /// Gives this many random parts, with popups in the garage. `why` is for the log.
    pub fn give(&self, why: &str, parts: u32) {
        if let Some(mut inventory) = self.inventory(why) {
            self.add_random(&mut inventory, why, parts)
                .into_iter()
                .for_each(popup::announce);
        }
    }

    /// Gives the random weapon of a new start. Unlike other parts, it comes even if the inventory cannot be read: one
    /// that the player owns is better than none.
    pub fn give_weapon(&self) {
        let inventory = self.player.inventory().unwrap_or_default();
        match pool::draw_start(|p| inventory.items.contains_key(&p), random()) {
            Some(weapon) => {
                self.add("START", weapon);
                popup::announce(weapon);
            }
            None => log!("START: no weapon left that the player does not own"),
        }
    }

    /// Adds this part, without a popup.
    pub fn add(&self, why: &str, part: ItemId) {
        log!("{why}: adding {part}");
        // SAFETY: the pattern identified the function, and the player is where it works.
        unsafe { grants::give(self.add_item, part) };
    }

    /// Adds random parts without popups, and returns them. Stops when the player owns every part.
    fn add_random(&self, inventory: &mut Inventory, why: &str, parts: u32) -> Vec<ItemId> {
        let mut added = Vec::new();
        for _ in 0..parts {
            let Some(part) = self.draw(inventory) else {
                log!("{why}: no part left that the player does not own");
                break;
            };
            self.add(why, part);
            added.push(part);
        }
        added
    }

    /// Picks a part that is not in the inventory, and notes it there.
    fn draw(&self, inventory: &mut Inventory) -> Option<ItemId> {
        let part = pool::draw(|p| inventory.items.contains_key(&p), &self.rewards.balance, random)?;
        inventory.items.insert(part, 1);
        Some(part)
    }

    /// Without it, no part is given: it might be one that the player owns.
    fn inventory(&self, why: &str) -> Option<Inventory> {
        let inventory = self.player.inventory();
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
            let mut inventory = self.inventory("CHEST");
            let new = lot.replace(self.rewards.parts_per_chest, || self.draw(inventory.as_mut()?))?;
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
            // What is not given here comes in the garage.
            let Some(mut inventory) = self.inventory("LOGHUNT") else {
                return Vec::new();
            };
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
            gifts
                .flat_map(|(why, parts)| self.add_random(&mut inventory, why, parts))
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

#[cfg(test)]
mod tests {
    use super::*;
    use ac6rl_core::config::Ini;
    use ac6rl_core::flags::Snapshot;
    use std::hint::black_box;

    /// The flags with only this one on, as the game keeps them.
    fn flags_with(flag: u32) -> Snapshot {
        let mut block = [0u8; 128];
        block[(flag % 1000 / 8) as usize] = 0x80 >> (flag % 8);
        // The manager, the head of its tree, and the tree's only node.
        let (mut manager, mut head, mut node) = ([0u64; 8], [0u64; 8], [0u64; 8]);
        head[1] = black_box(&node).as_ptr() as u64;
        head[3] = 1 << 8;
        let end = black_box(&head).as_ptr() as u64;
        node[0] = end;
        node[2] = end;
        node[4] = u64::from(flag / 1000);
        node[5] = 3;
        node[6] = black_box(&block).as_ptr() as u64;
        manager[3] = 1000 << 32;
        manager[4] = 125;
        manager[5] = end;
        manager[7] = end;
        black_box((&mut block, &mut head, &mut node));
        Snapshot::read(&Process, black_box(&mut manager).as_ptr() as u64, u32::MAX).unwrap()
    }

    #[test]
    fn a_reward_waits_while_the_inventory_cannot_be_read() {
        const WON: u32 = 2_106_405_403;
        let giver = Giver {
            add_item: 0,
            player: PlayerData(0),
            rewards: Ini::read("").config.rewards,
        };
        assert_eq!(ledger().follow_wins(4030, &flags_with(WON)), Some(1));
        giver.settle(false);
        assert!(!ledger().is_empty());
    }
}
