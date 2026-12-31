//! Starts a new game with the JAILBREAK frame, and swaps the weapons for a random one on the first
//! visit to the garage.

use crate::debug::{Award, random};
use crate::log;
use ac6rl_core::inventory::Inventory;
use ac6rl_core::memory::Memory;
use ac6rl_core::params::{Change, Tables};
use ac6rl_core::pool;
use ac6rl_core::start::{self, Weapon, Weapons};
use ac6rl_game::locate;
use ac6rl_game::popup::Job;
use ac6rl_game::process::Process;
use ac6rl_game::start::{Functions, before_reset};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Makes every new game start with the kit.
///
/// # Safety
/// `address` must be that of the function that resets the player.
pub unsafe fn replace_start(address: u64) -> Result<(), String> {
    let before = |mode, row| {
        /// Does something else, and does not use the row.
        const OTHER: u32 = 1;
        log!("START: the game resets the player, mode {mode}, row {row}");
        if mode == OTHER {
            return;
        }
        match change_start(row) {
            Ok(0) => {}
            Ok(changed) => log!("START: {changed} value(s) changed, a new game starts with the JAILBREAK frame"),
            Err(e) => log!("ERROR: a new game starts as in the unmodded game, {e}"),
        }
    };
    // SAFETY: the caller vouches for the address.
    unsafe { before_reset(address, Box::new(before)) }
}

/// Returns the number of values changed in the game's tables.
fn change_start(row: u32) -> Result<usize, String> {
    let singletons = locate::singletons();
    let names = ["CSRegulationManager", "SoloParamRepository"];
    let manager = names.iter().find_map(|n| Process.ptr(*singletons.get(*n)?));
    let tables = manager.and_then(|m| Tables::read(&Process, m));
    let changes = start::changes(&Process, &tables.ok_or("the tables are not loaded")?, row)?;
    apply("START", &changes)
}

/// Changes numbers in the game's tables, and returns how many. `why` is for the log.
pub fn apply(why: &str, changes: &[Change]) -> Result<usize, String> {
    for c in changes {
        // SAFETY: a number in a table, where the new one is as valid as the old.
        if !unsafe { Process.write(c.address, &c.new.to_le_bytes()) } {
            return Err(format!("{} cannot be changed", c.place));
        }
        log!("{why}: {}: {} -> {}", c.place, c.old, c.new);
    }
    Ok(changes.len())
}

/// How far the swap of weapons is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Not needed so far.
    Idle,
    Due,
    /// The game's thread is to take the weapons off the AC, or has done so at this time.
    Emptying,
    Emptied(Instant),
    Done,
}

static STAGE: Mutex<Stage> = Mutex::new(Stage::Idle);

fn stage() -> MutexGuard<'static, Stage> {
    STAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The first mission of a new game was won.
pub fn swap_weapons() {
    let mut stage = stage();
    if *stage == Stage::Idle {
        *stage = Stage::Due;
        log!("START: the weapons are to be swapped for a random one in the garage");
    }
}

/// The player is at the title screen, and may load another save.
pub fn forget_save() {
    *stage() = Stage::Idle;
}

/// What the swap takes.
#[derive(Clone, Copy, Debug)]
pub struct Swap {
    pub award: Award,
    /// Address of `GameDataMan`.
    pub game_data: u64,
    pub functions: Option<Functions>,
}

impl Swap {
    /// Does the next step if there is one, with `run`, which has to run it on the game's thread. Only
    /// while the player is in the garage. Returns whether other parts have to wait.
    pub fn step(self, run: impl FnOnce(Job) -> Result<(), Job>) -> bool {
        /// Lets the game finish with the AC before the weapons disappear.
        const PAUSE: Duration = Duration::from_millis(500);
        let mut stage = stage();
        let job: Job = match *stage {
            Stage::Idle | Stage::Done => return false,
            Stage::Due => Box::new(move || {
                *self::stage() = Stage::Emptied(Instant::now());
                self.empty_slots();
            }),
            Stage::Emptied(at) if at.elapsed() >= PAUSE => Box::new(move || {
                self.remove_weapons();
                self.give_weapon();
            }),
            Stage::Emptying | Stage::Emptied(_) => return true,
        };
        *stage = match *stage {
            Stage::Due => Stage::Emptying,
            // What is given after this goes through the game's thread as well, and so comes later.
            _ => Stage::Done,
        };
        // A job may have to run right here, and changes the stage.
        drop(stage);
        if run(job).is_err() {
            log!("ERROR: the weapons stay, the game's thread cannot be used");
            *self::stage() = Stage::Done;
            self.give_weapon();
        }
        true
    }

    /// The weapons, and the functions to work on them.
    fn read(&self) -> Option<(Functions, Weapons)> {
        let Some(functions) = self.functions else {
            log!("ERROR: the weapons stay, what removing them takes was not found with certainty");
            return None;
        };
        match Weapons::read(&Process, self.game_data) {
            Ok(weapons) => Some((functions, weapons)),
            Err(e) => {
                log!("ERROR: the weapons stay, {e}");
                None
            }
        }
    }

    fn empty_slots(&self) {
        let Some((functions, all)) = self.read() else { return };
        log!("START: {} weapon(s) to remove", all.weapons.len());
        for Weapon { item, index, slots } in &all.weapons {
            log!("START: {item} is at {index}, in slots {slots:x?}");
            for slot in slots {
                log!("START: emptying slot {slot:#x}");
                // SAFETY: the pattern identified the function. This is the game's thread, and the
                // frame was found where it has to be in what was read.
                unsafe { functions.empty(all.equipment, *slot) };
            }
        }
        let left = Weapons::read(&Process, self.game_data).map(|now| {
            let on_ac = now.weapons.into_iter().filter(|w| !w.slots.is_empty());
            on_ac.map(|w| w.item.to_string()).collect::<Vec<_>>()
        });
        log!("START: slots emptied, still on the AC: {left:?}");
    }

    fn remove_weapons(&self) {
        let Some((functions, all)) = self.read() else { return };
        // The last one first, which does not move the others.
        for Weapon { item, index, slots } in all.weapons.iter().rev() {
            if !slots.is_empty() {
                log!("ERROR: {item} stays, it is still on the AC in slots {slots:x?}");
                continue;
            }
            let there = || match Weapons::read(&Process, self.game_data) {
                Ok(now) => now.weapons.iter().any(|w| (w.item, w.index) == (*item, *index)),
                Err(_) => false,
            };
            if !there() {
                log!("ERROR: {item} is no longer at {index}, nothing removed");
                continue;
            }
            log!("START: removing {item} at {index}");
            // SAFETY: as above, and the weapon was still there.
            unsafe { functions.remove(all.inventory, *index) };
            if there() {
                log!("ERROR: {item} is still there");
            }
        }
        let left = Weapons::read(&Process, self.game_data).map(|now| now.weapons.len());
        log!("START: weapons removed, {left:?} left");
    }

    fn give_weapon(&self) {
        let inventory = Inventory::read(&Process, self.game_data).unwrap_or_default();
        match pool::draw_start(|p| inventory.items.contains_key(&p), random()) {
            Some(weapon) => self.award.give_part("START", weapon),
            None => log!("START: no weapon left that the player does not own"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ac6rl_core::item::ItemId;

    const FIRST: usize = 64;
    const ENTRIES: usize = 12;

    /// A player with an AC and an inventory, where the game's functions have them.
    #[repr(C)]
    struct Player {
        data: [u32; 0x800 / 4],
        entries: [[u32; 4]; ENTRIES],
    }

    impl Player {
        fn slot(&mut self, slot: usize) -> &mut u32 {
            &mut self.data[(0x24C + 4 * slot) / 4]
        }
        fn put_pointer(&mut self, at: usize, to: u64) {
            self.data[at / 4] = to as u32;
            self.data[at / 4 + 1] = (to >> 32) as u32;
        }
        fn items(&self) -> Vec<u32> {
            self.entries.iter().filter(|e| e[0] != 0).map(|e| e[1]).collect()
        }
    }

    static PLAYER: Mutex<u64> = Mutex::new(0);

    /// The game's stand-ins get addresses within this.
    fn player() -> &'static mut Player {
        // SAFETY: only the test below uses it, on one thread.
        unsafe { &mut *(*PLAYER.lock().unwrap() as *mut Player) }
    }

    unsafe extern "system" fn equip(at: u64, slot: u32, entry: *const [i32; 4], index: i32, last: i32) -> u64 {
        assert_eq!(at, *PLAYER.lock().unwrap() + 0x230);
        // SAFETY: the caller passes an entry of this size.
        assert_eq!(unsafe { entry.cast::<[i32; 3]>().read() }, [0, 0, -1]);
        assert_eq!((index, last), (-1, 0));
        *player().slot(slot as usize) = u32::MAX;
        0
    }

    unsafe extern "system" fn remove(at: u64, index: u32, quantity: i32) -> u64 {
        assert_eq!((at, quantity), (*PLAYER.lock().unwrap() + 0x600, 1));
        let p = player();
        assert!(!(0..0x34).any(|slot| *p.slot(slot) == index), "still on the AC");
        p.entries[index as usize - FIRST] = [0; 4];
        0
    }

    unsafe extern "system" fn add(item: *const u32, _: i32) -> bool {
        let free = player().entries.iter_mut().find(|e| e[0] == 0).unwrap();
        // SAFETY: the caller passes an item.
        *free = [1, unsafe { item.read() }, 1, 0];
        true
    }

    #[test]
    fn swaps_all_weapons_for_a_random_one() {
        let mut new = Box::new(Player {
            data: [0; 0x800 / 4],
            entries: [[0; 4]; ENTRIES],
        });
        let frame = [50, 51, 52, 53].map(|n| ItemId::from_lot(1, n * 1_000_000 + 900_000).0);
        let weapons = [10_010_100, 20_010_000, 30_020_100];
        let hidden = 299_100;
        let items = weapons.into_iter().chain([hidden]).chain(frame);
        for (entry, item) in new.entries.iter_mut().zip(items) {
            *entry = [1, item, 1, 0];
        }
        (0..0x34).for_each(|slot| *new.slot(slot) = u32::MAX);
        for (slot, index) in [
            (0, 1),
            (1, 0),
            (3, 2),
            (6, 3),
            (0x12, 4),
            (0x13, 5),
            (0x14, 6),
            (0x15, 7),
        ] {
            *new.slot(slot) = (FIRST + index) as u32;
        }
        let list = new.entries.as_ptr() as u64;
        new.put_pointer(0x610, list);
        new.put_pointer(0x630, list);
        new.data[0x618 / 4] = ENTRIES as u32;
        new.data[0x61C / 4] = FIRST as u32;
        new.data[0x670 / 4] = (FIRST + ENTRIES - 1) as u32;
        let manager = [0, Box::into_raw(new) as u64];
        *PLAYER.lock().unwrap() = manager[1];
        type Equip = unsafe extern "system" fn(u64, u32, *const [i32; 4], i32, i32) -> u64;
        let swap = Swap {
            award: Award(add as unsafe extern "system" fn(*const u32, i32) -> bool as *const () as u64),
            game_data: manager.as_ptr() as u64,
            functions: Some(Functions {
                equip: equip as Equip as *const () as u64,
                remove: remove as unsafe extern "system" fn(u64, u32, i32) -> u64 as *const () as u64,
            }),
        };
        let now = |job: Job| {
            job();
            Ok(())
        };

        assert!(!swap.step(now), "nothing to do yet");
        swap_weapons();
        assert!(swap.step(now), "takes them off the AC");
        let left: Vec<_> = (0..0x34).filter(|s| *player().slot(*s) != u32::MAX).collect();
        assert_eq!(left, [6, 0x12, 0x13, 0x14, 0x15], "hidden parts and the frame stay");
        assert_eq!(player().items().len(), 8, "nothing is removed yet");
        assert!(swap.step(now), "waits");
        assert_eq!(player().items().len(), 8);
        std::thread::sleep(Duration::from_millis(600));
        assert!(swap.step(now));
        assert!(!swap.step(now), "done");
        swap_weapons();
        assert!(!swap.step(now), "only once");

        let mut items = player().items();
        items.retain(|i| *i != hidden && !frame.contains(i));
        assert_eq!((items.len(), player().items().len()), (1, 6), "one weapon: {items:?}");
        assert!(pool::draw_start(|p| p.0 != items[0], 0).is_some(), "of the right kind");

        // Without the functions, no weapon is touched. The new one still comes.
        forget_save();
        swap_weapons();
        let broken = Swap {
            functions: None,
            ..swap
        };
        assert!(broken.step(Err));
        assert!(!broken.step(Err));
        assert_eq!(player().items().len(), 7);
    }
}
