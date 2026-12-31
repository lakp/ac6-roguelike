//! Testing shortcuts. Unlike the rest of this build, these change the game.

use crate::log;
use ac6rl_core::flags::{self, Snapshot};
use ac6rl_core::memory::Memory;
use ac6rl_core::mission::{self, Step, Win};
use ac6rl_core::params::enemy_hp;
use ac6rl_game::process::Process;
use std::time::{Duration, Instant};

/// Takes the running mission to a win through its own progress flags. The log shows which
/// steps the game made by itself, and so which flags it really acts on.
#[derive(Debug)]
pub struct WinAttempt {
    start: Instant,
    win: Win,
    earned: i32,
}

impl WinAttempt {
    pub fn start(flags: &Snapshot, earned: i32) -> Option<Self> {
        let Some(base) = mission::running(flags) else {
            log!("F2: ignored, no mission is running");
            return None;
        };
        log!("F2: winning the mission with flags {base}+");
        Some(Self {
            start: Instant::now(),
            win: Win::new(base, Duration::ZERO),
            earned,
        })
    }

    /// Returns true once there is nothing left to do.
    pub fn poll(&mut self, manager: u64, flags: &Snapshot, earned: i32) -> bool {
        let now = self.start.elapsed();
        let secs = now.as_secs();
        match self.win.step(now, flags, earned > self.earned) {
            Step::Wait => return false,
            Step::Reached(flag) => log!("F2: the game set {} by itself, {secs} s", self.win.flag(flag)),
            Step::Force(list) => {
                for flag in list.iter().map(|f| self.win.flag(*f)) {
                    log!(
                        "F2: {} {flag}, {secs} s",
                        if set_flag(manager, flag) {
                            "set"
                        } else {
                            "COULD NOT SET"
                        }
                    );
                }
            }
            Step::PaidOut => {
                log!("F2: WORKED, paid out after {secs} s");
                return true;
            }
            Step::GaveUp => {
                log!("F2: gave up after {secs} s, no payout");
                return true;
            }
        }
        false
    }
}

fn set_flag(manager: u64, flag: u32) -> bool {
    flags::locate(&Process, manager, flag).is_some_and(|(addr, mask)| {
        // SAFETY: turns on one event flag, which the game itself does in every won mission.
        Process
            .u8(addr)
            .is_some_and(|b| unsafe { Process.write(addr, &[b | mask]) })
    })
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
