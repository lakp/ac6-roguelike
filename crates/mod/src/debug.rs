//! Testing shortcuts. Unlike the rest of this build, these change the game.

use crate::log;
use ac6rl_core::flags::{self, Snapshot};
use ac6rl_core::inventory::Inventory;
use ac6rl_core::memory::Memory;
use ac6rl_core::mission::{Evidence, Refusal, Step, Win};
use ac6rl_core::params::enemy_hp;
use ac6rl_core::pool;
use ac6rl_game::grants;
use ac6rl_game::process::Process;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::Instant;

const IN_GARAGE: u32 = 5011;
const SORTIE_LOADING: u32 = 5084;

/// Adds a random part the player does not own, through the add-item function at `function`.
pub fn award(function: u64, flags: &Snapshot, inventory: &Inventory) {
    if !flags.is_set(IN_GARAGE) || flags.is_set(SORTIE_LOADING) {
        log!("F1: ignored, only works in the garage");
        return;
    }
    // Each `RandomState` has different keys, which makes this a random number.
    let random = RandomState::new().build_hasher().finish();
    let Some(part) = pool::draw(|p| inventory.items.contains_key(&p), random) else {
        log!("F1: every part is owned already");
        return;
    };
    log!("F1: adding {part}");
    // SAFETY: the caller passes one of the two add-item functions, and the player is in the garage.
    unsafe { grants::give(function, part) };
}

/// Wins the running mission, by reporting its last objective as done.
#[derive(Debug, Default)]
pub struct Winner {
    running: Option<(Win, Instant)>,
}

impl Winner {
    pub fn start(&mut self, flags: &Snapshot) {
        if self.running.is_some() {
            log!("F2: already winning this mission");
            return;
        }
        match Win::new(flags) {
            Ok(win) => {
                if win.evidence() == Evidence::Name {
                    log!("F2: guessing how this mission is won, from the names of its events");
                }
                self.running = Some((win, Instant::now()));
            }
            Err(Refusal::NoMission) => log!("F2: ignored, no mission is running"),
            Err(Refusal::Unknown(id)) => log!("F2: ignored, not known yet how mission {id} is won"),
        }
    }

    /// `manager` is the event flag manager that `flags` was just read from.
    pub fn step(&mut self, manager: u64, flags: &Snapshot) {
        let Some((win, start)) = &mut self.running else { return };
        let message = match win.step(start.elapsed(), flags) {
            Step::Wait => return,
            Step::Set(events) => {
                for flag in events.into_iter().filter(|f| !flags.is_set(*f)) {
                    let done = set_flag(manager, flag);
                    log!("F2: {flag} {}", if done { "set" } else { "could not be set" });
                }
                return;
            }
            Step::ObjectiveMet => {
                log!("F2: the game accepted the objective");
                return;
            }
            Step::Won => "the game counts the mission as won",
            Step::Ignored => "stopped, the game did not react",
            Step::Stopped => "stopped, the mission was left or did not finish",
        };
        log!("F2: {message}");
        self.running = None;
    }
}

fn set_flag(manager: u64, flag: u32) -> bool {
    let Some((address, mask)) = flags::locate(&Process, manager, flag) else {
        return false;
    };
    // SAFETY: turns on one event flag, which the game's scripts do all the time.
    Process
        .u8(address)
        .is_some_and(|old| unsafe { Process.write(address, &[old | mask]) })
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
}
