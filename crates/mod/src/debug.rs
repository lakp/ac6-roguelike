//! What the testing keys do, apart from F4 and F9, which the rules take care of.

use crate::game::{Game, in_garage, set_flag};
use crate::{diagnostics, log};
use ac6rl_core::esd::{self, Wait};
use ac6rl_core::flags::Snapshot;
use ac6rl_core::inventory::Inventory;
use ac6rl_core::mission;
use ac6rl_core::params::enemy_hp;
use ac6rl_core::pool::Balance;
use ac6rl_game::game_thread;
use ac6rl_game::health;
use ac6rl_game::locate::SET_HEALTH;
use ac6rl_game::process::Process;
use std::time::{Duration, Instant};

/// F1: adds a random part the player does not own. The popup for it shows in the garage.
pub fn award_part(game: &Game, balance: &Balance) {
    let Some(((award, game_data), flags)) = game.award().zip(game.game_data_man()).zip(game.flags()) else {
        log!("F1: ignored, the game is not ready or its add-item function was not found");
        return;
    };
    if !in_garage(&flags) && !mission::running(&flags) {
        log!("F1: ignored, only works in the garage and during missions");
        return;
    }
    let balance = *balance;
    let give = move || match Inventory::read(&Process, game_data) {
        Some(inventory) => award.give_random("F1", &inventory, &balance, 1),
        None => log!("F1: ignored, the inventory cannot be read"),
    };
    if !game_thread::run(Box::new(give)) {
        log!("F1: ignored, the game's thread cannot be used");
    }
}

/// F2: wins the running mission.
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
    pub fn win(&mut self, game: &Game) {
        let Some((manager, flags)) = game.event_flag_man().zip(game.flags()) else {
            log!("F2: ignored, the game is not ready");
            return;
        };
        if !mission::running(&flags) {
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

/// Makes enemies die in one hit. Ordinary ones that spawn while it is on get 1 AP. For ACs, whose
/// AP depends on their parts, any damage is made fatal.
#[derive(Debug, Default)]
pub struct WeakEnemies {
    /// Where each changed value is, and what it was.
    original: Vec<(u64, u32)>,
}

impl WeakEnemies {
    /// F3.
    pub fn press(&mut self, game: &Game) {
        let health = game.function(SET_HEALTH).zip(game.slot("WorldChrMan"));
        match game.tables().and_then(|t| t.rows(&Process, "NpcParam")) {
            Some(rows) => self.toggle(&rows, health),
            None => log!("F3: ignored, the enemy table is not loaded"),
        }
    }

    /// `health` has the addresses that [`health::one_hit_kills`] needs.
    fn toggle(&mut self, rows: &[(u32, u64)], health: Option<(u64, u64)>) {
        let on = self.original.is_empty();
        match health {
            // SAFETY: the caller found both, each without doubt.
            Some((set, characters)) => match unsafe { health::one_hit_kills(on, set, characters, diagnostics::hits()) }
            {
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
        weak.toggle(&rows, None);
        assert_eq!(hp(), [1, 1700]);
        weak.toggle(&rows, None);
        assert_eq!(hp(), [470, 1700]);
        weak.toggle(&rows, None);
        assert_eq!(hp(), [1, 1700]);
    }
}
