//! Mission progress, which each mission reports through its own block of event flags.
//!
//! A mission's flags start at 2,100,000,000 + 10,000 x its `mstID`. The last four digits
//! are the ID of the script event that sets the flag, and events 5400-5499 are shared by
//! all missions. Arena fights do not use them.

use crate::flags::Snapshot;
use std::time::Duration;

const FIRST: u32 = 2_100_000_000;
const PER_MISSION: u32 = 10_000;

const STARTED: u32 = 5401;
const OBJECTIVE_MET: u32 = 5402;
const RESULT_SUCCESS: u32 = 5403;
const DEBRIEFED: u32 = 5404;
const ENDED: u32 = 5405;
/// Not part of a mission's block. Comes on together with `DEBRIEFED`.
const WON: u32 = 5074;

/// Base of the running mission's flags, from the moment the player has control until its
/// objective is met.
pub fn running(s: &Snapshot) -> Option<u32> {
    s.set_flags()
        .into_iter()
        .filter(|f| *f >= FIRST && f % PER_MISSION == STARTED)
        .map(|f| f - STARTED)
        .find(|base| !s.is_set(base + OBJECTIVE_MET))
}

/// Name of a flag from the shared range.
pub fn label(flag: u32) -> Option<&'static str> {
    if flag < FIRST {
        return None;
    }
    Some(match flag % PER_MISSION {
        STARTED => "mission: started",
        OBJECTIVE_MET => "mission: in-mission part over",
        RESULT_SUCCESS => "mission: result success",
        DEBRIEFED => "mission: success debriefing over",
        ENDED => "mission: success ending over",
        5413 => "mission: result failure",
        5414 => "mission: failure debriefing over",
        5415 => "mission: failure ending over",
        5424 => "mission: success screen",
        5425 => "mission: failure screen",
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Wait,
    /// The game reached this flag without help.
    Reached(u32),
    /// The game has stalled, or this is the start: turn these on.
    Force(&'static [u32]),
    PaidOut,
    GaveUp,
}

/// Milestones of a won mission in the order recorded, and how long to let the game get to
/// each before forcing it. In play the second took up to 28 s, but only for dialogue.
const MILESTONES: [(&[u32], u32, Duration); 3] = [
    (&[OBJECTIVE_MET], OBJECTIVE_MET, Duration::ZERO),
    (&[RESULT_SUCCESS, DEBRIEFED, WON], DEBRIEFED, Duration::from_secs(8)),
    (&[ENDED], ENDED, Duration::from_secs(12)),
];
const PAYOUT: Duration = Duration::from_secs(12);

/// Walks the running mission to a successful end.
#[derive(Clone, Copy, Debug)]
pub struct Win {
    base: u32,
    next: usize,
    since: Duration,
}

impl Win {
    pub fn new(base: u32, now: Duration) -> Self {
        Self {
            base,
            next: 0,
            since: now,
        }
    }

    /// Full ID of a flag named in a `Step`.
    pub fn flag(&self, flag: u32) -> u32 {
        if flag == WON { flag } else { self.base + flag }
    }

    pub fn step(&mut self, now: Duration, flags: &Snapshot, paid: bool) -> Step {
        if paid {
            return Step::PaidOut;
        }
        let waited = now.saturating_sub(self.since);
        let Some(&(force, key, patience)) = MILESTONES.get(self.next) else {
            return if waited >= PAYOUT { Step::GaveUp } else { Step::Wait };
        };
        let step = if flags.is_set(self.flag(key)) {
            Step::Reached(key)
        } else if waited >= patience {
            Step::Force(force)
        } else {
            return Step::Wait;
        };
        self.next += 1;
        self.since = now;
        step
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u32 = 2_101_400_000;
    const fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn finds_the_running_mission() {
        assert_eq!(running(&Snapshot::of(&[3400, 2_106_002_000])), None, "garage");
        assert_eq!(running(&Snapshot::of(&[BASE + 5300])), None, "sortie cutscene");
        assert_eq!(running(&Snapshot::of(&[2001, BASE + 5401])), Some(BASE));
        assert_eq!(
            running(&Snapshot::of(&[BASE + 5401, BASE + 5402])),
            None,
            "already over"
        );
    }

    #[test]
    fn follows_a_game_that_takes_over() {
        let mut w = Win::new(BASE, s(0));
        let mut on = vec![BASE + 5401];
        assert_eq!(w.step(s(0), &Snapshot::of(&on), false), Step::Force(&[5402]));
        on.push(BASE + 5402);
        assert_eq!(w.step(s(5), &Snapshot::of(&on), false), Step::Wait);
        on.push(BASE + 5404);
        assert_eq!(w.step(s(6), &Snapshot::of(&on), false), Step::Reached(5404));
        on.push(BASE + 5405);
        assert_eq!(w.step(s(14), &Snapshot::of(&on), false), Step::Reached(5405));
        assert_eq!(w.step(s(17), &Snapshot::of(&on), true), Step::PaidOut);
    }

    #[test]
    fn forces_a_game_that_stalls_then_gives_up() {
        let mut w = Win::new(BASE, s(100));
        let none = Snapshot::default();
        assert_eq!(w.step(s(100), &none, false), Step::Force(&[5402]));
        assert_eq!(w.step(s(107), &none, false), Step::Wait);
        assert_eq!(w.step(s(108), &none, false), Step::Force(&[5403, 5404, 5074]));
        assert_eq!(w.step(s(120), &none, false), Step::Force(&[5405]));
        assert_eq!(w.step(s(131), &none, false), Step::Wait);
        assert_eq!(w.step(s(132), &none, false), Step::GaveUp);
        assert_eq!((w.flag(5402), w.flag(5074)), (BASE + 5402, 5074));
    }

    #[test]
    fn labels_only_mission_flags() {
        assert!(label(BASE + 5402).is_some());
        assert!(label(5402).is_none() && label(BASE + 2000).is_none());
    }
}
