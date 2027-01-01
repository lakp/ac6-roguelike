//! Starts a new game with the JAILBREAK frame, and resets the player's parts in the garage: to the
//! starter kit, with one random weapon. That happens on the first visit and after an ending.

use crate::award::{Award, random};
use crate::{detail, log};
use ac6rl_core::inventory::Inventory;
use ac6rl_core::memory::Memory;
use ac6rl_core::params::{Change, Tables};
use ac6rl_core::pool;
use ac6rl_core::start::{self, Part, Parts};
use ac6rl_game::game_thread::Job;
use ac6rl_game::locate;
use ac6rl_game::process::Process;
use ac6rl_game::start::{Functions, before_reset};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Makes every new game start with the kit.
///
/// # Safety
/// `address` must be that of the function that resets the player.
pub unsafe fn replace_start(address: u64) -> Result<(), String> {
    let before = |mode, row| {
        /// Does something else, and does not use the row.
        const OTHER: u32 = 1;
        detail!("START: the game resets the player, mode {mode}, row {row}");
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
        detail!("{why}: {}: {} -> {}", c.place, c.old, c.new);
    }
    Ok(changes.len())
}

/// What a reset consists of. The game gets a moment between these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// Add what is missing of the kit.
    Complete,
    /// Put the kit on the AC, and take the weapons off it.
    Equip,
    /// Remove everything else and give a random weapon.
    Remove,
}

/// How far the reset is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Not needed so far.
    Idle,
    /// This step is next, a moment after the one before it ended.
    Next(Step, Option<Instant>),
    /// The game's thread is to do it.
    Running(Step),
    Done,
}

/// Resets the parts, when asked to, as soon as the player is in the garage.
#[derive(Clone, Debug)]
pub struct Reset {
    /// What removing parts takes, if it was found.
    functions: Option<Functions>,
    /// The game's thread goes on with it too.
    stage: Arc<Mutex<Stage>>,
}

/// What the steps of a reset work on.
#[derive(Clone, Copy, Debug)]
struct Player {
    award: Award,
    /// Address of `GameDataMan`.
    game_data: u64,
}

impl Reset {
    pub fn new(functions: Option<Functions>) -> Self {
        let stage = Arc::new(Mutex::new(Stage::Idle));
        Self { functions, stage }
    }

    fn stage(&self) -> MutexGuard<'_, Stage> {
        self.stage.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The first mission of a new game was won. Only counts once for each save.
    pub fn first_visit(&self) {
        let mut stage = self.stage();
        if *stage == Stage::Idle {
            *stage = Stage::Next(Step::Complete, None);
            log!("START: the weapons are to be swapped for a random one in the garage");
        }
    }

    /// Asks for a reset. If one is under way, it starts over.
    pub fn request(&self) {
        *self.stage() = Stage::Next(Step::Complete, None);
    }

    /// The player is at the title screen, and may load another save.
    pub fn forget_save(&self) {
        *self.stage() = Stage::Idle;
    }

    /// Does the next step if there is one, with `run`, which has to run it on the game's thread. Only
    /// while the player is in the garage. Returns whether other parts have to wait.
    pub fn step(&self, award: Award, game_data: u64, run: impl FnOnce(Job) -> bool) -> bool {
        /// Lets the game finish with the AC before the parts disappear.
        const PAUSE: Duration = Duration::from_millis(500);
        let mut stage = self.stage();
        let step = match *stage {
            Stage::Idle | Stage::Done => return false,
            Stage::Next(step, since) if since.is_none_or(|s| s.elapsed() >= PAUSE) => step,
            Stage::Next(..) | Stage::Running(_) => return true,
        };
        *stage = Stage::Running(step);
        // The tests run the job right here, and it changes the stage.
        drop(stage);
        let reset = self.clone();
        run(Box::new(move || {
            // Not if the player has left since, or if it is to start over.
            let wanted = || *reset.stage() == Stage::Running(step);
            if wanted() {
                let next = reset.run(step, Player { award, game_data });
                let next = next.map_or(Stage::Done, |s| Stage::Next(s, Some(Instant::now())));
                let mut stage = reset.stage();
                if *stage == Stage::Running(step) {
                    *stage = next;
                }
            }
        }));
        true
    }

    /// Returns the step that follows.
    fn run(&self, step: Step, player: Player) -> Option<Step> {
        // The random weapon comes in any case.
        let Some((functions, all)) = self.read(player) else {
            player.finish();
            return None;
        };
        match step {
            Step::Complete => {
                for part in all.missing() {
                    player.award.add("START", part);
                }
                Some(Step::Equip)
            }
            Step::Equip => {
                player.equip(functions, &all);
                Some(Step::Remove)
            }
            Step::Remove => {
                player.remove(functions, &all);
                player.finish();
                None
            }
        }
    }

    /// The parts, and the functions to work on them.
    fn read(&self, player: Player) -> Option<(Functions, Parts)> {
        let Some(functions) = self.functions else {
            log!("ERROR: the parts stay, what removing them takes was not found with certainty");
            return None;
        };
        match Parts::read(&Process, player.game_data) {
            Ok(parts) => Some((functions, parts)),
            Err(e) => {
                log!("ERROR: the parts stay, {e}");
                None
            }
        }
    }
}

impl Player {
    fn equip(&self, functions: Functions, all: &Parts) {
        for part in all.missing() {
            log!("ERROR: {part} could not be added, the AC keeps what it has in its place");
        }
        for (Part { item, index, entry, .. }, slot) in all.to_equip() {
            match slot {
                Ok(slot) => {
                    detail!("START: putting {item} from {index} in slot {slot:#x}");
                    // SAFETY: the pattern identified the function. This is the game's thread, the
                    // part was just read, and the slot is for its kind.
                    unsafe { functions.equip(all.equipment, slot, *entry, *index) };
                }
                Err(e) => log!("ERROR: {item} stays off the AC, {e}"),
            }
        }
        for Part { item, index, slots, .. } in all.to_take_off() {
            detail!("START: {item} is at {index}, in slots {slots:x?}");
            for slot in slots {
                detail!("START: emptying slot {slot:#x}");
                // SAFETY: as above, and a slot for weapons may be empty.
                unsafe { functions.empty(all.equipment, *slot) };
            }
        }
        let on_ac = Parts::read(&Process, self.game_data).map(|now| {
            let on_ac = now.parts.into_iter().filter(|p| !p.slots.is_empty());
            on_ac
                .map(|p| format!("{:x?} {}", p.slots, p.item))
                .collect::<Vec<_>>()
                .join(", ")
        });
        detail!("START: now on the AC: {on_ac:?}");
    }

    fn remove(&self, functions: Functions, all: &Parts) {
        let count = all.to_remove().count();
        log!("START: {count} part(s) to remove");
        for Part { item, index, slots, .. } in all.to_remove() {
            if !slots.is_empty() {
                log!("ERROR: {item} stays, it is still on the AC in slots {slots:x?}");
                continue;
            }
            let there = || match Parts::read(&Process, self.game_data) {
                Ok(now) => now.parts.iter().any(|p| (p.item, p.index) == (*item, *index)),
                Err(_) => false,
            };
            if !there() {
                log!("ERROR: {item} is no longer at {index}, nothing removed");
                continue;
            }
            detail!("START: removing {item} at {index}");
            // SAFETY: as above, and the part was still there.
            unsafe { functions.remove(all.inventory, *index) };
            if there() {
                log!("ERROR: {item} is still there");
            }
        }
        let left = Parts::read(&Process, self.game_data).map(|now| now.parts.len());
        log!("START: parts removed, {left:?} left");
    }

    /// Gives the random weapon.
    fn finish(&self) {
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
    const ENTRIES: usize = 24;

    /// A player with an AC and an inventory, where the game's functions have them.
    #[repr(C)]
    struct Fake {
        data: [u32; 0x800 / 4],
        entries: [[u32; 4]; ENTRIES],
    }

    impl Fake {
        fn slot(&mut self, slot: usize) -> &mut u32 {
            &mut self.data[(0x24C + 4 * slot) / 4]
        }
        fn put_pointer(&mut self, at: usize, to: u64) {
            self.data[at / 4] = to as u32;
            self.data[at / 4 + 1] = (to >> 32) as u32;
        }
        fn slots(&mut self) -> Vec<u32> {
            (0..0x34).map(|slot| *self.slot(slot)).collect()
        }
        fn items(&self) -> Vec<u32> {
            self.entries.iter().filter(|e| e[0] != 0).map(|e| e[1]).collect()
        }
    }

    static PLAYER: Mutex<u64> = Mutex::new(0);

    /// The game's stand-ins get addresses within this.
    fn player() -> &'static mut Fake {
        // SAFETY: only the test below uses it, on one thread.
        unsafe { &mut *(*PLAYER.lock().unwrap() as *mut Fake) }
    }

    unsafe extern "system" fn equip(at: u64, slot: u32, entry: *const (u64, i32, i32), index: i32, last: i32) -> u64 {
        let p = player();
        assert_eq!(at, *PLAYER.lock().unwrap() + 0x230);
        // SAFETY: the caller passes an entry of this size.
        let entry = unsafe { entry.read() };
        let expected = match usize::try_from(index) {
            Ok(index) => p.entries[index - FIRST].as_ptr() as u64,
            Err(_) => 0,
        };
        assert_eq!(entry, (expected, index, 0));
        assert_eq!(last, 0);
        *p.slot(slot as usize) = index as u32;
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

    fn now(job: Job) -> bool {
        job();
        true
    }

    fn never(_: Job) -> bool {
        panic!("nothing is to run");
    }

    /// Runs all steps, with the breaks between them.
    fn run(reset: &Reset, award: Award, game_data: u64) {
        for step in 0..3 {
            let (before, slots) = (player().items(), player().slots());
            assert!(reset.step(award, game_data, now), "step {step}");
            if step < 2 {
                let (after, same) = (player().items(), slots == player().slots());
                assert!(reset.step(award, game_data, never), "waits");
                assert_eq!((player().items(), same), (after.clone(), same));
                assert!(before.iter().all(|i| after.contains(i)), "nothing is removed yet");
                std::thread::sleep(Duration::from_millis(600));
            }
        }
        assert!(!reset.step(award, game_data, never), "done");
    }

    #[test]
    fn leaves_the_kit_and_a_random_weapon() {
        let mut new = Box::new(Fake {
            data: [0; 0x800 / 4],
            entries: [[0; 4]; ENTRIES],
        });
        let gear: Vec<_> = start::gear().map(|p| p.0).collect();
        let weapons = [10_010_100, 20_010_000, 30_020_100];
        let hidden = 299_100;
        let items = weapons.into_iter().chain([hidden]).chain(gear.iter().copied());
        for (entry, item) in new.entries.iter_mut().zip(items) {
            *entry = [1, item, 1, 0];
        }
        (0..0x34).for_each(|slot| *new.slot(slot) = u32::MAX);
        const GEAR_SLOTS: [usize; 7] = [0x12, 0x13, 0x14, 0x15, 0x17, 0x19, 0x18];
        let gear_slots = GEAR_SLOTS.into_iter().zip(4..);
        for (slot, index) in [(0, 1), (1, 0), (3, 2), (6, 3)].into_iter().chain(gear_slots) {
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
        type Equip = unsafe extern "system" fn(u64, u32, *const (u64, i32, i32), i32, i32) -> u64;
        let award = Award(add as unsafe extern "system" fn(*const u32, i32) -> bool as *const () as u64);
        let game_data = manager.as_ptr() as u64;
        let reset = Reset::new(Some(Functions {
            equip: equip as Equip as *const () as u64,
            remove: remove as unsafe extern "system" fn(u64, u32, i32) -> u64 as *const () as u64,
        }));
        let weapon = || {
            let mut items = player().items();
            items.retain(|i| *i != hidden && !gear.contains(i));
            assert_eq!(items.len(), 1, "one weapon");
            assert_eq!(player().items().len(), 9, "the kit and hidden parts stay");
            assert!(pool::draw_start(|p| p.0 != items[0], 0).is_some(), "of the right kind");
            items[0]
        };
        let on_ac = |slot: usize| {
            let index = *player().slot(slot) as usize;
            player().entries[index - FIRST][1]
        };

        // The first visit: only the weapons change.
        assert!(!reset.step(award, game_data, never), "nothing to do yet");
        reset.first_visit();
        run(&reset, award, game_data);
        let used: Vec<_> = (0..0x34).filter(|s| *player().slot(*s) != u32::MAX).collect();
        assert_eq!(used, [6, 0x12, 0x13, 0x14, 0x15, 0x17, 0x18, 0x19]);
        let first = weapon();
        reset.first_visit();
        assert!(!reset.step(award, game_data, never), "only once");

        // Later: other parts on the AC, without a booster, and some of the kit is missing.
        let p = player();
        let others = [50_010_000, 51_010_000, 52_010_000, 53_010_000].map(|p| ItemId::from_lot(1, p).0);
        let others = others
            .into_iter()
            .chain([ItemId::from_lot(5, 65_010_200).0, ItemId::from_lot(7, 70_010_300).0]);
        let others: Vec<_> = others.chain([30_270_000]).collect();
        for (i, item) in others.iter().enumerate() {
            p.entries[12 + i] = [1, *item, 1, 0];
        }
        for (slot, i) in [0x12, 0x13, 0x14, 0x15, 0x18, 0x19, 2].into_iter().zip(12..) {
            *p.slot(slot) = (FIRST + i) as u32;
        }
        *p.slot(0x17) = u32::MAX;
        p.entries.iter_mut().find(|e| e[1] == gear[0]).unwrap().fill(0);
        reset.request();
        run(&reset, award, game_data);
        assert!(GEAR_SLOTS.into_iter().map(on_ac).eq(gear.iter().copied()));
        assert_eq!(*player().slot(2), u32::MAX);
        assert_ne!(weapon(), 30_270_000);
        assert!(player().items().iter().filter(|i| **i == first).count() <= 1);

        // Without the functions, no part is touched. The new weapon still comes.
        let broken = Reset::new(None);
        broken.first_visit();
        assert!(broken.step(award, game_data, now));
        assert!(!broken.step(award, game_data, never));
        assert_eq!(player().items().len(), 10);
    }

    #[test]
    fn a_new_request_is_never_lost() {
        let jobs = Mutex::new(Vec::new());
        let later = |job| {
            jobs.lock().unwrap().push(job);
            true
        };
        // Nothing is at these addresses, so that a job that runs only changes the stage.
        let step = |reset: &Reset| reset.step(Award(0), 0, later);
        let run_jobs = || jobs.lock().unwrap().drain(..).for_each(|job| job());
        let reset = Reset::new(None);
        reset.request();
        assert!(step(&reset) && step(&reset));
        assert_eq!(jobs.lock().unwrap().len(), 1, "it waits for the first job");
        *reset.stage() = Stage::Running(Step::Remove);
        reset.request();
        run_jobs();
        assert_eq!(
            *reset.stage(),
            Stage::Next(Step::Complete, None),
            "the old job does nothing"
        );
        assert!(step(&reset));
        reset.forget_save();
        run_jobs();
        assert_eq!(*reset.stage(), Stage::Idle, "another save may be loaded");
    }
}
