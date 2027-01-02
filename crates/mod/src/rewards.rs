//! Gives parts: random ones for missions and in place of those in chests and for Loghunt and the arena, and those of a
//! new start.

use crate::game::{EventFlags, PlayerData};
use crate::{detail, log};
use ac6rl_core::config::Rewards;
use ac6rl_core::inventory::Inventory;
use ac6rl_core::item::ItemId;
use ac6rl_core::ledger::{Gift, Ledger, gifts_for};
use ac6rl_core::loghunt::Reached;
use ac6rl_core::pool;
use ac6rl_core::sync::lock;
use ac6rl_game::chest::{self, After};
use ac6rl_game::grants;
use ac6rl_game::loghunt::{self, Changes, Functions};
use ac6rl_game::popup;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::{Arc, Mutex};

/// What the player has still to get. The rules, and the chest and Loghunt functions of the game, all work with it. Must
/// not be locked while the game's own functions run.
pub type SharedLedger = Arc<Mutex<Ledger>>;

/// A random number.
fn random() -> u64 {
    // Each `RandomState` has different keys.
    RandomState::new().build_hasher().finish()
}

/// Gives parts. Only on the game's thread, and while the player is in the garage or in a mission.
#[derive(Clone, Debug)]
pub struct Giver {
    /// Address of the game's function that adds an item.
    pub add_item: u64,
    pub player: PlayerData,
    /// They tell which mission is next, if they were found.
    pub flags: Option<EventFlags>,
    pub rewards: Rewards,
    pub ledger: SharedLedger,
}

impl Giver {
    /// Whether there is anything to give.
    pub fn owes(&self) -> bool {
        // Without the inventory, the player may own it.
        let owned = |part| self.player.inventory().is_none_or(|i| i.items.contains_key(&part));
        !lock(&self.ledger).is_empty() || self.needle(owned).is_some()
    }

    /// Gives what the player has earned, for one mission at a time, with popups in the garage. It all waits while the
    /// inventory cannot be read.
    pub fn settle(&self) {
        let Some(mut inventory) = self.player.inventory() else {
            return;
        };
        let needle = self.needle(|part| inventory.items.contains_key(&part));
        let gifts = lock(&self.ledger).take(&self.rewards, needle);
        for part in self.add_gifts(&mut inventory, gifts) {
            popup::announce(part);
        }
    }

    /// The VE-60SNA for the next mission, if the player needs one.
    fn needle(&self, owned: impl Fn(ItemId) -> bool) -> Option<ItemId> {
        let is_on = |flag| self.flags.and_then(|f| f.is_on(flag)) == Some(true);
        pool::needle(is_on, owned, random())
    }

    /// Gives this many random parts, with popups in the garage. `why` is for the log.
    pub fn give(&self, why: &str, parts: u32) {
        let Some(mut inventory) = self.inventory(why) else {
            return;
        };
        for part in self.add_random(&mut inventory, why, parts) {
            popup::announce(part);
        }
    }

    /// Gives the random weapon of a new start. Unlike other parts, it comes even if the inventory cannot be read: one
    /// that the player owns is better than none. Returns the weapon.
    pub fn give_weapon(&self) -> Option<ItemId> {
        let inventory = self.player.inventory().unwrap_or_default();
        let weapon = pool::draw_start(|p| inventory.items.contains_key(&p), random());
        match weapon {
            Some(weapon) => {
                self.add("START", weapon);
                popup::announce(weapon);
            }
            None => log!("START: no weapon left that the player does not own"),
        }
        weapon
    }

    /// Adds this part, without a popup.
    pub fn add(&self, why: &str, part: ItemId) {
        log!("{why}: adding {part}");
        // SAFETY: the pattern identified the function, and the player is where it works.
        unsafe { grants::give(self.add_item, part) };
    }

    /// Adds all of this without popups, and returns the parts.
    fn add_gifts(&self, inventory: &mut Inventory, gifts: Vec<Gift>) -> Vec<ItemId> {
        let mut added = Vec::new();
        for gift in gifts {
            match gift {
                Gift::Part(why, part) => {
                    inventory.items.insert(part, 1);
                    self.add(why, part);
                    added.push(part);
                }
                Gift::Random(why, parts) => added.extend(self.add_random(inventory, why, parts)),
            }
        }
        added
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
            lock(&self.ledger).opened_chest(&new.added);
            let giver = self.clone();
            let after: After = Box::new(move || {
                if new.left > 0 {
                    giver.give("CHEST", new.left);
                }
            });
            Some((new.lot, after))
        };
        // SAFETY: the caller vouches for the address.
        unsafe { chest::change_lots(address, Box::new(change)) }
    }

    /// # Safety
    /// The addresses must be those of the functions that `Functions` describes.
    pub unsafe fn replace_loghunt(self, functions: Functions) -> Result<(), String> {
        let flags = self.flags.ok_or("the event flags were not found with certainty")?;
        let ledger = Arc::clone(&self.ledger);
        let give = move |reached: &[Reached]| {
            // What is not given here comes in the garage.
            let Some(mut inventory) = self.inventory("LOGHUNT") else {
                return Vec::new();
            };
            let due = lock(&self.ledger).during_results(reached, |flag| flags.is_on(flag));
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
            self.add_gifts(&mut inventory, gifts_for(&self.rewards, &due))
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
        lock(&ledger).replace_loghunt();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ac6rl_core::config::Ini;
    use ac6rl_core::flags::Snapshot;

    #[test]
    fn a_reward_waits_while_the_inventory_cannot_be_read() {
        const WON: u32 = 2_106_405_403;
        let giver = Giver {
            add_item: 0,
            player: PlayerData(0),
            flags: None,
            rewards: Ini::read("").config.rewards,
            ledger: SharedLedger::default(),
        };
        assert_eq!(lock(&giver.ledger).follow_wins(4030, &Snapshot::of(&[WON])), Some(1));
        giver.settle();
        assert!(giver.owes());
    }
}
