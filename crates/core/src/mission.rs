//! Mission progress, which each mission reports through its own block of event flags.
//!
//! A mission's flags start at 2,100,000,000 + 10,000 x its `mstID`. The last four digits
//! are the ID of the script event that sets the flag when it ends. A state machine starts
//! the events and moves the mission on when certain ones have ended. Events 5400-5499 are
//! shared by all missions, and are results: setting their flags changes nothing.

use crate::flags::Snapshot;
use std::time::Duration;

const FIRST: u32 = 2_100_000_000;
const PER_MISSION: u32 = 10_000;

const STARTED: u32 = 5401;
const OBJECTIVE_MET: u32 = 5402;
const WON: u32 = 5403;

/// Name of a flag from the shared range.
pub fn label(flag: u32) -> Option<&'static str> {
    if flag < FIRST {
        return None;
    }
    Some(match flag % PER_MISSION {
        STARTED => "mission: started",
        OBJECTIVE_MET => "mission: in-mission part over",
        WON => "mission: result success",
        5404 => "mission: success debriefing over",
        5405 => "mission: success ending over",
        5413 => "mission: result failure",
        5414 => "mission: FAILED",
        5415 => "mission: failure ending over",
        5424 => "mission: success screen",
        5425 => "mission: failure screen",
        _ => return None,
    })
}

/// Events whose end should win a mission.
#[derive(Debug)]
struct Goal {
    mst_id: u32,
    evidence: Evidence,
    /// Ended just before the in-mission part did.
    objective: &'static [u32],
    /// Ended between that and the result.
    closing: &'static [u32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evidence {
    /// These events ended when the mission was won in play.
    Seen,
    /// Only the names of the events suggest it.
    Name,
}

const fn seen(mst_id: u32, objective: &'static [u32], closing: &'static [u32]) -> Goal {
    Goal {
        mst_id,
        evidence: Evidence::Seen,
        objective,
        closing,
    }
}

const fn named(mst_id: u32, objective: &'static [u32]) -> Goal {
    Goal {
        mst_id,
        evidence: Evidence::Name,
        objective,
        closing: &[],
    }
}

#[rustfmt::skip]
const GOALS: [Goal; 17] = [
    seen(140, &[2660], &[3091]),                // Destroy the Weaponized Mining Ship
    seen(250, &[2752], &[2753, 2754, 2099]),    // Operation Wallclimber
    seen(260, &[2906], &[2950, 2904, 2838]),    // Attack the Watchpoint
    seen(350, &[3950], &[3600]),                // Retrieve Combat Logs
    // Investigate BAWS Arsenal No. 2. Which of the two ends the in-mission part was not recorded.
    seen(360, &[3950, 3705], &[3951, 3952, 3953]),
    named(130, &[2000]),                        // Breach the Karman Line
    named(180, &[2000]),                        // Defend the Dam Complex
    named(280, &[2000]),                        // Prisoner Rescue
    named(370, &[2213, 2214]),                  // Infiltrate Grid 086
    named(400, &[2704]),                        // Attack the Refueling Base
    named(660, &[2000]),                        // Historic Data Recovery
    named(680, &[2000]),                        // Destroy the Ice Worm
    named(750, &[2701]),                        // Shut Down the Closure Satellites
    named(810, &[2910]),                        // Obstruct the Mandatory Inspection
    named(860, &[2000]),                        // Escape
    named(880, &[2000]),                        // Eliminate "Cinder" Carla
    named(1090, &[2010, 2000]),                 // Intercept the Redguns
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Wait,
    /// Turn these on.
    Set(Vec<u32>),
    /// The game reacted by ending the in-mission part.
    ObjectiveMet,
    /// The game has counted the mission as won.
    Won,
    /// The game did not react.
    Ignored,
    /// The mission ended some other way, or the game stalled later on.
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Start,
    Objective,
    Closing,
    Forced,
}

/// Wins the running mission.
#[derive(Debug)]
pub struct Win {
    base: u32,
    goal: &'static Goal,
    phase: Phase,
    since: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoMission,
    /// The `mstID` of a mission whose goal is not known.
    Unknown(u32),
}

impl Win {
    const REACTION: Duration = Duration::from_secs(5);
    /// Closing dialogue took up to 28 seconds in play, so this cuts some of it short.
    const CLOSING: Duration = Duration::from_secs(12);
    const FORCED: Duration = Duration::from_secs(30);

    pub fn new(flags: &Snapshot) -> Result<Self, Refusal> {
        let base = flags
            .set_flags()
            .into_iter()
            .filter(|f| *f >= FIRST && f % PER_MISSION == STARTED)
            .map(|f| f - STARTED)
            .find(|base| !flags.is_set(base + OBJECTIVE_MET))
            .ok_or(Refusal::NoMission)?;
        let mst_id = (base - FIRST) / PER_MISSION;
        let goal = GOALS
            .iter()
            .find(|g| g.mst_id == mst_id)
            .ok_or(Refusal::Unknown(mst_id))?;
        Ok(Self {
            base,
            goal,
            phase: Phase::Start,
            since: Duration::ZERO,
        })
    }

    pub fn evidence(&self) -> Evidence {
        self.goal.evidence
    }

    /// `now` is the time since `new`.
    pub fn step(&mut self, now: Duration, flags: &Snapshot) -> Step {
        let on = |event| flags.is_set(self.base + event);
        if !on(STARTED) {
            return Step::Stopped;
        }
        if on(WON) {
            return Step::Won;
        }
        let waited = now.saturating_sub(self.since);
        let all = |events: &[u32]| Step::Set(events.iter().map(|e| self.base + e).collect());
        let (phase, step) = match self.phase {
            Phase::Start => (Phase::Objective, all(self.goal.objective)),
            Phase::Objective if on(OBJECTIVE_MET) => (Phase::Closing, Step::ObjectiveMet),
            Phase::Objective if waited >= Self::REACTION => return Step::Ignored,
            Phase::Closing if waited >= Self::CLOSING => (Phase::Forced, all(self.goal.closing)),
            Phase::Forced if waited >= Self::FORCED => return Step::Stopped,
            _ => return Step::Wait,
        };
        self.phase = phase;
        self.since = now;
        step
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u32 = 2_102_600_000;
    const fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn labels_only_mission_flags() {
        assert_eq!(label(2_102_605_414), Some("mission: FAILED"));
        assert!(label(5402).is_none() && label(2_101_402_000).is_none());
    }

    #[test]
    fn refuses_without_a_known_running_mission() {
        let refusal = |flags: &[u32]| Win::new(&Snapshot::of(flags)).err();
        assert_eq!(refusal(&[3400, 2_106_002_000]), Some(Refusal::NoMission), "garage");
        assert_eq!(refusal(&[BASE + 5300]), Some(Refusal::NoMission), "sortie cutscene");
        assert_eq!(refusal(&[BASE + 5401, BASE + 5402]), Some(Refusal::NoMission), "over");
        assert_eq!(refusal(&[2_101_105_401]), Some(Refusal::Unknown(110)));
        assert_eq!(refusal(&[BASE + 5401]), None);
    }

    #[test]
    fn goals_are_unique() {
        assert!(
            GOALS
                .iter()
                .all(|g| GOALS.iter().filter(|o| o.mst_id == g.mst_id).count() == 1)
        );
    }

    #[test]
    fn follows_the_game_to_the_win() {
        let mut on = vec![BASE + 5401];
        let mut w = Win::new(&Snapshot::of(&on)).unwrap();
        assert_eq!(w.step(s(0), &Snapshot::of(&on)), Step::Set(vec![BASE + 2906]));
        assert_eq!(w.step(s(1), &Snapshot::of(&on)), Step::Wait);
        on.push(BASE + 5402);
        assert_eq!(w.step(s(2), &Snapshot::of(&on)), Step::ObjectiveMet);
        assert_eq!(w.step(s(13), &Snapshot::of(&on)), Step::Wait);
        assert_eq!(
            w.step(s(14), &Snapshot::of(&on)),
            Step::Set(vec![BASE + 2950, BASE + 2904, BASE + 2838])
        );
        on.push(BASE + 5403);
        assert_eq!(w.step(s(15), &Snapshot::of(&on)), Step::Won);
    }

    #[test]
    fn stops_when_ignored_or_when_the_mission_is_left() {
        let on = Snapshot::of(&[BASE + 5401]);
        let mut w = Win::new(&on).unwrap();
        w.step(s(0), &on);
        assert_eq!(w.step(s(5), &on), Step::Ignored);
        assert_eq!(w.step(s(5), &Snapshot::default()), Step::Stopped);
    }
}
