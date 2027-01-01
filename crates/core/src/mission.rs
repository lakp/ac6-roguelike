//! Mission progress, which each mission reports through its own block of event flags.
//!
//! A mission's flags start at 2,100,000,000 + 10,000 x its `mstID`. The last four digits
//! are the ID of the script event that sets the flag when it ends. A state machine starts
//! the events and moves the mission on when certain ones have ended. It does not look at the
//! flags: setting them by hand changes nothing.

use crate::flags::Snapshot;
use crate::start::FIRST_MISSION;

const FIRST: u32 = 2_100_000_000;
const PER_MISSION: u32 = 10_000;

const STARTED: u32 = 5401;
const OBJECTIVE_MET: u32 = 5402;
const WON: u32 = 5403;
const LOST: u32 = 5413;
const SUCCESS_OVER: u32 = 5405;
const SUCCESS_SCREEN: u32 = 5424;

/// Name of a flag from the shared range.
#[cfg(feature = "diagnostics")]
pub fn label(flag: u32) -> Option<&'static str> {
    if flag < FIRST {
        return None;
    }
    Some(match flag % PER_MISSION {
        STARTED => "mission: started",
        OBJECTIVE_MET => "mission: in-mission part over",
        WON => "mission: result success",
        5404 => "mission: success debriefing over",
        SUCCESS_OVER => "mission: success ending over",
        LOST => "mission: result failure",
        5414 => "mission: FAILED",
        5415 => "mission: failure ending over",
        SUCCESS_SCREEN => "mission: success screen",
        5425 => "mission: failure screen",
        _ => return None,
    })
}

/// Whether the player has control in a mission whose objective is not met yet.
pub fn running(flags: &Snapshot) -> bool {
    any(flags, STARTED, &[OBJECTIVE_MET])
}

/// Whether a mission is over, but not yet won or lost.
pub fn undecided(flags: &Snapshot) -> bool {
    any(flags, OBJECTIVE_MET, &[WON, LOST])
}

/// Whether a mission is won, but neither shows its success screen nor is it over.
pub fn before_results(flags: &Snapshot) -> bool {
    any(flags, WON, &[SUCCESS_SCREEN, SUCCESS_OVER])
}

/// Whether the results screen, with its large popups, is open or was in this mission.
pub fn results(flags: &Snapshot) -> bool {
    any(flags, SUCCESS_SCREEN, &[])
}

/// Whether a mission is won, as long as its flags stay on.
pub fn won(flags: &Snapshot) -> bool {
    any(flags, WON, &[]) || any(flags, SUCCESS_OVER, &[])
}

/// Counts the story missions won. Each earns a reward, except the first: after that one the player
/// gets a random weapon instead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Earned {
    /// Rewards to hand out on the next visit to the garage. Some missions follow another directly.
    pub rewards: u32,
    /// The flag of the last win counted, for as long as it stays on.
    counted: Option<u32>,
}

impl Earned {
    /// `row` is that of the current mission in `MissionParam`. Returns whether there was a new win.
    pub fn update(&mut self, row: i32, flags: &Snapshot) -> bool {
        // The garage is 9001, the training missions are 92xx and the arena is 94xx.
        const STORY: std::ops::Range<i32> = 1..9000;
        if row < 0 {
            // Back at the title screen: the next save may be another one.
            self.rewards = 0;
        }
        let won = |f: &u32| *f >= FIRST && *f % PER_MISSION == WON;
        let won = flags.set_flags().into_iter().find(won);
        // A save can be loaded with the flag of its last win still on.
        let new = won.is_some() && won != self.counted && STORY.contains(&row);
        self.counted = won;
        self.rewards += u32::from(new && row != FIRST_MISSION);
        new
    }
}

/// Whether any mission has the flag of one event on, and those of the others off.
fn any(flags: &Snapshot, on: u32, off: &[u32]) -> bool {
    flags
        .set_flags()
        .iter()
        .filter(|f| **f >= FIRST && **f % PER_MISSION == on)
        .any(|f| off.iter().all(|event| !flags.is_set(f - on + event)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "diagnostics")]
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

    #[test]
    fn a_mission_is_undecided_until_its_result() {
        let undecided = |events: &[u32]| undecided(&Snapshot::of(events));
        assert!(!undecided(&[2_108_905_401]));
        assert!(undecided(&[2_108_905_401, 2_108_905_402]));
        assert!(!undecided(&[2_108_905_402, 2_108_905_403]));
        assert!(!undecided(&[2_108_905_402, 2_108_905_413]));
    }

    #[test]
    fn a_win_stays_known_to_the_end() {
        let won = |events: &[u32]| won(&Snapshot::of(events));
        assert!(won(&[2_107_505_403]) && won(&[2_107_505_405]));
        assert!(!won(&[2_107_505_401, 2_107_505_402]) && !won(&[2_107_505_413]));
    }

    #[test]
    fn each_story_win_earns_one_reward() {
        let mut earned = Earned::default();
        let mut update = |row, events: &[u32]| (earned.update(row, &Snapshot::of(events)), earned.rewards);
        assert_eq!(update(4030, &[2_106_405_401]), (false, 0));
        assert_eq!(update(4030, &[2_106_405_403]), (true, 1));
        assert_eq!(update(4030, &[2_106_405_403, 2_106_405_404]), (false, 1), "same win");
        assert_eq!(update(4200, &[2_108_605_401]), (false, 1), "no garage in between");
        assert_eq!(update(4200, &[2_108_605_403]), (true, 2));
        assert_eq!(update(9001, &[2_108_605_403]), (false, 2));
        assert_eq!(update(9001, &[]), (false, 2));
        assert_eq!(update(4200, &[2_108_605_403]), (true, 3), "the same mission again");
        assert_eq!(update(-1, &[]), (false, 0), "title screen");
    }

    #[test]
    fn the_first_mission_earns_nothing() {
        let mut earned = Earned::default();
        assert!(
            earned.update(FIRST_MISSION, &Snapshot::of(&[2_100_105_403])),
            "still a win"
        );
        assert_eq!(earned.rewards, 0);
        assert!(earned.update(2020, &Snapshot::of(&[2_100_205_403])));
        assert_eq!(earned.rewards, 1);
    }

    #[test]
    fn losing_training_and_loading_earn_nothing() {
        let mut earned = Earned::default();
        for (row, flag) in [(2050, 2_102_605_413), (9200, 2_109_005_403), (9001, 2_102_605_403)] {
            assert!(!earned.update(row, &Snapshot::of(&[flag])));
        }
        assert_eq!(earned.rewards, 0);
    }

    #[test]
    fn results_follow_a_win() {
        let before = |events: &[u32]| before_results(&Snapshot::of(events));
        assert!(!before(&[2_104_605_402]));
        assert!(before(&[2_104_605_402, 2_104_605_403, 2_104_605_404]));
        assert!(!before(&[2_104_605_403, 2_104_605_424]));
        assert!(results(&Snapshot::of(&[2_104_605_424])) && !results(&Snapshot::of(&[2_104_605_403])));
        assert!(!before(&[2_108_905_403, 2_108_905_405]), "has no such screen");
    }
}
