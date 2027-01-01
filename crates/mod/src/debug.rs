//! Testing shortcuts. Unlike the rest of this build, these change the game.

use crate::log;
use ac6rl_core::esd::{self, Wait};
use ac6rl_core::flags::{self, Snapshot};
use ac6rl_core::inventory::Inventory;
use ac6rl_core::item::ItemId;
use ac6rl_core::memory::Memory;
use ac6rl_core::mission;
use ac6rl_core::params::enemy_hp;
use ac6rl_core::pool::{self, Odds};
use ac6rl_core::watch::{Muter, Verdict};
use ac6rl_game::grants;
use ac6rl_game::health::{self, Hit};
use ac6rl_game::popup;
use ac6rl_game::process::Process;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::{Duration, Instant};

const IN_GARAGE: u32 = 5011;
const SORTIE_LOADING: u32 = 5084;

/// A random number.
pub fn random() -> u64 {
    // Each `RandomState` has different keys.
    RandomState::new().build_hasher().finish()
}

/// Awards parts, with the game's function at this address.
#[derive(Clone, Copy, Debug)]
pub struct Award(pub u64);

impl Award {
    /// Adds a random part the player does not own. The popup for it shows in the garage.
    pub fn give(self, flags: &Snapshot, inventory: &Inventory, odds: &Odds) {
        if !in_garage(flags) && !mission::running(flags) {
            log!("F1: ignored, only works in the garage and during missions");
            return;
        }
        self.give_random("F1", inventory, odds, 1);
    }

    /// The same with several parts, for a caller that knows the player is in the garage. Stops when
    /// there are none left. `why` is for the log.
    pub fn give_random(self, why: &str, inventory: &Inventory, odds: &Odds, parts: u32) {
        for part in self.add_random(why, inventory, odds, parts) {
            popup::announce(part);
        }
    }

    /// Adds this part, with a popup in the garage.
    pub fn give_part(self, why: &str, part: ItemId) {
        self.add(why, part);
        popup::announce(part);
    }

    /// Adds this part without a popup.
    pub fn add(self, why: &str, part: ItemId) {
        log!("{why}: adding {part}");
        // SAFETY: the caller found it by its code, and the player is where it works.
        unsafe { grants::give(self.0, part) };
    }

    /// The same as `give_random` without popups. Returns the parts.
    pub fn add_random(self, why: &str, inventory: &Inventory, odds: &Odds, parts: u32) -> Vec<ItemId> {
        let mut added = Vec::new();
        for _ in 0..parts {
            let owned = |p| inventory.items.contains_key(&p) || added.contains(&p);
            let Some(part) = pool::draw(owned, odds, random) else {
                log!("{why}: no part left that the player does not own");
                break;
            };
            self.add(why, part);
            added.push(part);
        }
        added
    }
}

pub fn in_garage(flags: &Snapshot) -> bool {
    flags.is_set(IN_GARAGE) && !flags.is_set(SORTIE_LOADING)
}

/// Wins the running mission.
///
/// The state machine that decides how a mission ends is the same for all of them. It ends in a win
/// when the mission's own part says so, or when this flag is on. The garage turns it off.
///
/// After that some parts of the mission's own run. They can wait for something that did not happen
/// yet, so each gets skipped if it takes too long.
#[derive(Debug, Default)]
pub enum Winner {
    #[default]
    Idle,
    Asked,
    /// Since when, unless that part was skipped already.
    Ending(Option<Instant>),
    Results(Instant),
}

const WIN: u32 = 5051;
/// The success screen normally follows a win after two seconds.
const PATIENCE: Duration = Duration::from_secs(3);
const RESULTS_PATIENCE: Duration = Duration::from_secs(5);

impl Winner {
    pub fn win(&mut self, manager: u64, flags: &Snapshot) {
        if !mission::running(flags) {
            log!("F2: ignored, only works during missions");
            return;
        }
        let done = set_flag(manager, WIN, true);
        log!("F2: told the game to win the mission: {done}");
        if done {
            *self = Self::Asked;
        }
    }

    /// `machines` is the address of `EsdRepository`.
    pub fn step(&mut self, manager: u64, flags: &Snapshot, machines: Option<u64>) {
        match self {
            Self::Asked if !mission::running(flags) => {
                // Turn it off once it has done its work, so that it cannot win the next one too.
                let reset = set_flag(manager, WIN, false);
                log!("F2: the mission is over, flag reset: {reset}");
                *self = Self::Ending(Some(Instant::now()));
            }
            Self::Ending(_) if mission::before_results(flags) => *self = Self::Results(Instant::now()),
            Self::Ending(since) if mission::undecided(flags) => {
                if since.take_if(|s| s.elapsed() > PATIENCE).is_some() {
                    skip(machines, &[Wait::Ending]);
                }
            }
            Self::Results(since) if mission::before_results(flags) => {
                if since.elapsed() > RESULTS_PATIENCE {
                    skip(machines, &[Wait::Debriefing, Wait::BeforeResults]);
                    *self = Self::Idle;
                }
            }
            Self::Ending(_) | Self::Results(_) => *self = Self::Idle,
            _ => {}
        }
    }
}

/// Changes the missions that are loaded, normally one. They are loaded anew for each sortie.
fn skip(repository: Option<u64>, waits: &[Wait]) {
    let machines = repository.map(|r| esd::machines(&Process, r)).unwrap_or_default();
    for machine in machines.iter().filter(|m| m.name.starts_with("t01")) {
        for wait in waits {
            let changes = esd::skip(&Process, machine, *wait);
            // SAFETY: gives conditions the formula of another one, which stays loaded as long.
            let done = changes.iter().filter(|(at, new)| unsafe { Process.write(*at, new) });
            log!(
                "F2: {} takes too long at {wait:?}, skipped {} of {}",
                machine.name,
                done.count(),
                changes.len()
            );
        }
    }
}

/// Returns whether it could be set.
pub fn set_flag(manager: u64, flag: u32, on: bool) -> bool {
    let Some((address, mask)) = flags::locate(&Process, manager, flag) else {
        return false;
    };
    let new = |old: u8| if on { old | mask } else { old & !mask };
    // SAFETY: changes one event flag, which the game's scripts do all the time.
    Process
        .u8(address)
        .is_some_and(|old| unsafe { Process.write(address, &[new(old)]) })
}

/// Logs the first hits on each target.
fn hit_logger() -> impl Fn(Hit) + Send + Sync {
    let muter = std::sync::Mutex::new(Muter::new(4));
    move |h| {
        let verdict = muter.lock().map(|mut m| m.check(h.health));
        if !matches!(verdict, Ok(Verdict::Skip)) {
            log!(
                "F3: hit {:x}: AP {} -> {}, normally {}",
                h.health,
                h.before,
                h.after,
                h.normal
            );
        }
    }
}

/// Makes enemies die in one hit. Ordinary ones that spawn while it is on get 1 AP. For ACs, whose
/// AP depends on their parts, any damage is made fatal.
#[derive(Debug, Default)]
pub struct WeakEnemies {
    /// Where each changed value is, and what it was.
    original: Vec<(u64, u32)>,
}

impl WeakEnemies {
    /// `health` has the addresses that [`health::one_hit_kills`] needs.
    pub fn toggle(&mut self, rows: &[(u32, u64)], health: Option<(u64, u64)>) {
        let on = self.original.is_empty();
        match health {
            // SAFETY: the caller found both, each without doubt.
            Some((set, characters)) => match unsafe { health::one_hit_kills(on, set, characters, hit_logger()) } {
                Ok(()) => log!("F3: any damage is fatal, except to you: {on}"),
                Err(e) => log!("F3: does not work on ACs, {e}"),
            },
            None => log!("F3: does not work on ACs, the function for AP was not found"),
        }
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
        weak.toggle(&rows, None);
        assert_eq!(hp(), [1, 1700]);
        weak.toggle(&rows, None);
        assert_eq!(hp(), [470, 1700]);
        weak.toggle(&rows, None);
        assert_eq!(hp(), [1, 1700]);
    }
}
