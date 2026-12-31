//! Testing shortcuts. Unlike the rest of this build, these change the game.

use crate::log;
use ac6rl_core::flags::Snapshot;
use ac6rl_core::inventory::Inventory;
use ac6rl_core::mission::{self, Path, Progress};
use ac6rl_core::params::enemy_hp;
use ac6rl_core::pool;
use ac6rl_core::watch::ranges;
use ac6rl_game::grants;
use ac6rl_game::process::Process;
use ac6rl_game::scripts;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::{Duration, Instant};

const IN_GARAGE: u32 = 5011;
const SORTIE_LOADING: u32 = 5084;

/// The game's functions and objects that giving a part takes.
#[derive(Clone, Copy, Debug)]
pub struct Award {
    pub add_item: u64,
    /// `PushPopup` and `MapItemMan`.
    pub popup: Option<(u64, u64)>,
}

impl Award {
    /// Adds a random part the player does not own. During a mission it is also added to the parts
    /// that the game shows after a win.
    pub fn give(self, flags: &Snapshot, inventory: &Inventory) {
        let in_garage = flags.is_set(IN_GARAGE) && !flags.is_set(SORTIE_LOADING);
        let in_mission = mission::running(flags).is_some();
        if !in_garage && !in_mission {
            log!("F1: ignored, only works in the garage and during missions");
            return;
        }
        // Each `RandomState` has different keys, which makes this a random number.
        let random = RandomState::new().build_hasher().finish();
        let Some(part) = pool::draw(|p| inventory.items.contains_key(&p), random) else {
            log!("F1: every part is owned already");
            return;
        };
        log!("F1: adding {part}");
        // SAFETY: the caller found these by their code, and the player is where they work.
        unsafe {
            grants::give(self.add_item, part);
            if in_mission {
                let shown = self
                    .popup
                    .is_some_and(|(push, manager)| grants::announce_later(push, manager, part));
                log!("F1: added to the parts shown after the mission: {shown}");
            }
        }
    }
}

/// Wins the running mission, by letting its events end at once.
#[derive(Debug, Default)]
pub struct Winner {
    /// The mission's first flag, when it started, and how far it was.
    running: Option<(u32, Instant, Progress)>,
}

impl Winner {
    const PATIENCE: Duration = Duration::from_secs(120);

    pub fn start(&mut self, flags: &Snapshot) {
        let Some(base) = mission::running(flags) else {
            log!("F2: ignored, no mission is running");
            return;
        };
        let path = Path::of(base);
        if path == Path::Unknown {
            log!("F2: this mission was never won while recording, so all its events are used");
        }
        log!("F2: looking for the mission's script");
        std::thread::spawn(move || {
            // SAFETY: asked for by the player, on a testing build.
            let events = unsafe { scripts::remove_waits(|event| path.contains(event)) };
            log!(
                "F2: removed {} waits, from events {}",
                events.len(),
                ranges(&unique(events))
            );
        });
        self.running = Some((base, Instant::now(), Progress::Running));
    }

    pub fn step(&mut self, flags: &Snapshot) {
        let Some((base, start, last)) = &mut self.running else {
            return;
        };
        let now = mission::progress(flags, *base);
        let done = if now != *last {
            *last = now;
            match now {
                Progress::Left => log!("F2: the mission was left"),
                Progress::Running => log!("F2: the mission started again"),
                Progress::ObjectiveMet => log!("F2: the game accepted the objective"),
                Progress::Won => log!("F2: the game counts the mission as won"),
            }
            matches!(now, Progress::Left | Progress::Won)
        } else if start.elapsed() > Self::PATIENCE {
            log!("F2: not won after {} s", Self::PATIENCE.as_secs());
            true
        } else {
            false
        };
        if done {
            self.running = None;
        }
    }
}

fn unique(mut ids: Vec<u32>) -> Vec<u32> {
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// Gives ordinary enemies 1 AP. Applies to enemies that spawn while it is on.
#[derive(Debug, Default)]
pub struct WeakEnemies {
    /// Where each changed value is, and what it was.
    original: Vec<(u64, u32)>,
}

impl WeakEnemies {
    pub fn toggle(&mut self, rows: &[(u32, u64)]) {
        // SAFETY (both writes): replaces a row's hit points with another valid value.
        if self.original.is_empty() {
            self.original = rows.iter().filter_map(|(_, row)| enemy_hp(&Process, *row)).collect();
            self.original
                .retain(|(addr, _)| unsafe { Process.write(*addr, &1u32.to_le_bytes()) });
            log!("F3: weak enemies ON, {} types changed", self.original.len());
        } else {
            let all = self.original.len();
            self.original
                .retain(|(addr, hp)| !unsafe { Process.write(*addr, &hp.to_le_bytes()) });
            log!(
                "F3: weak enemies OFF, {} of {all} types restored",
                all - self.original.len()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ac6rl_core::memory::Memory;

    #[test]
    fn weak_enemies_can_be_undone() {
        let row = |team: u8, hp: u32| {
            let mut r = vec![0u8; 0x200];
            r[0x24..0x28].copy_from_slice(&hp.to_le_bytes());
            r[0x133] = team;
            r
        };
        let (enemy, ally) = (row(5, 470), row(3, 1700));
        let rows = [(1, enemy.as_ptr() as u64), (2, ally.as_ptr() as u64)];
        let hp = || rows.map(|(_, r)| Process.i32(r + 0x24).unwrap());
        let mut weak = WeakEnemies::default();
        weak.toggle(&rows);
        assert_eq!(hp(), [1, 1700]);
        weak.toggle(&rows);
        assert_eq!(hp(), [470, 1700]);
        weak.toggle(&rows);
        assert_eq!(hp(), [1, 1700]);
    }

    #[test]
    fn a_part_joins_the_list_unless_it_is_full() {
        static LAST: std::sync::Mutex<(u64, u32)> = std::sync::Mutex::new((0, 0));
        extern "system" fn push(list: u64, item: *const u32) {
            // SAFETY: called with a valid item below.
            *LAST.lock().unwrap() = (list, unsafe { *item });
        }
        let mut manager = [0u64; 0x20];
        let at = manager.as_mut_ptr() as u64;
        let add = |id| unsafe { grants::announce_later(push as *const () as u64, at, ac6rl_core::item::ItemId(id)) };
        assert!(add(7));
        assert_eq!(*LAST.lock().unwrap(), (at + grants::POPUPS, 7));
        // SAFETY: inside the array.
        unsafe { (at as *mut u64).byte_add(0xD0).write_volatile(6) };
        assert!(!add(8));
        assert_eq!(LAST.lock().unwrap().1, 7);
    }
}
