//! Mission progress, which each mission reports through its own block of event flags.
//!
//! A mission's flags start at 2,100,000,000 + 10,000 x its `mstID`. The last four digits
//! are the ID of the script event that sets the flag when it ends. A state machine starts
//! the events and moves the mission on when certain ones have ended. It does not look at the
//! flags: setting them by hand changes nothing.

use crate::flags::Snapshot;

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

/// Whether the player has control in a mission whose objective is not met yet.
pub fn running(flags: &Snapshot) -> bool {
    let started = |f: &u32| *f >= FIRST && f % PER_MISSION == STARTED;
    flags
        .set_flags()
        .iter()
        .filter(|f| started(f))
        .any(|f| !flags.is_set(f - STARTED + OBJECTIVE_MET))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_only_mission_flags() {
        assert_eq!(label(2_102_605_414), Some("mission: FAILED"));
        assert!(label(5402).is_none() && label(2_101_402_000).is_none());
    }

    #[test]
    fn a_mission_runs_until_its_objective_is_met() {
        let running = |events: &[u32]| running(&Snapshot::of(events));
        assert!(!running(&[2_102_605_300]), "sortie cutscene");
        assert!(running(&[2_102_605_401]));
        assert!(!running(&[2_102_605_401, 2_102_605_402]));
        assert!(!running(&[3400, 2_106_002_000]), "garage");
    }
}
