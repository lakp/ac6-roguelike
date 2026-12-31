//! Testing shortcuts. Unlike the rest of this build, these change the game.

use crate::log;
use ac6rl_core::flags::{self, MISSION_WON, Snapshot};
use ac6rl_core::memory::Memory;
use ac6rl_core::params::enemy_hp;
use ac6rl_game::process::Process;
use std::time::{Duration, Instant};

/// The payout came 7 to 10 seconds after the flag in every mission recorded.
const PAYOUT_TIMEOUT: Duration = Duration::from_secs(30);

/// Raises the flag that comes on when a mission is won. Whether the game acts on it, or
/// only reports with it, is what the log line that follows tells us.
#[derive(Debug)]
pub struct WinAttempt {
    at: Instant,
    earned: i32,
}

impl WinAttempt {
    pub fn start(manager: u64, flags: &Snapshot, earned: i32) -> Option<Self> {
        if !flags::in_mission(flags) {
            log!("F2: ignored, not in a mission");
            return None;
        }
        let set = flags::locate(&Process, manager, MISSION_WON).is_some_and(|(addr, mask)| {
            // SAFETY: sets one event flag, which the game itself does at this point of a mission.
            Process
                .u8(addr)
                .is_some_and(|b| unsafe { Process.write(addr, &[b | mask]) })
        });
        log!("F2: mission-won flag {}", if set { "set" } else { "could not be set" });
        set.then(|| Self {
            at: Instant::now(),
            earned,
        })
    }

    /// Logs the outcome once it is known.
    pub fn finished(&self, earned: i32) -> bool {
        let secs = self.at.elapsed().as_secs();
        if earned > self.earned {
            log!("F2: WORKED, paid out after {secs} s");
        } else if self.at.elapsed() > PAYOUT_TIMEOUT {
            log!("F2: no payout after {secs} s, the flag alone does not end a mission");
        } else {
            return false;
        }
        true
    }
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
