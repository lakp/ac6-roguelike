//! Missions: what their rows stand for, and their progress, which each reports through its own block of event flags.
//!
//! A mission's flags start at 2,100,000,000 + 10,000 x its `mstID`. The last four digits
//! are the ID of the script event that sets the flag when it ends. A state machine starts
//! the events and moves the mission on when certain ones have ended. It does not look at the
//! flags: setting them by hand changes nothing.

use crate::flags::{MISSIONS, Snapshot};

/// Illegal Entry.
pub const FIRST_MISSION: i32 = 2010;
pub const GARAGE: i32 = 9001;

/// What the row of the current mission in `MissionParam` stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// There is no mission, as at the title screen. For a moment, this is also so on the way from one to another.
    None,
    /// A mission of the story.
    Story,
    Garage,
    /// An arena fight.
    Arena,
    /// Training, and rows that are not used.
    Other,
}

impl Place {
    pub fn of(row: i32) -> Self {
        match row {
            ..=-1 => Self::None,
            1..=8999 => Self::Story,
            GARAGE => Self::Garage,
            9400..=9499 => Self::Arena,
            _ => Self::Other,
        }
    }
}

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
    if flag < MISSIONS {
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

/// Notices when a story mission is won.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wins {
    /// The flag of the last win noticed, for as long as it stays on.
    last: Option<u32>,
}

impl Wins {
    pub const fn new() -> Self {
        Self { last: None }
    }

    /// `row` is that of the current mission in `MissionParam`. Returns whether there was a new win.
    pub fn update(&mut self, row: i32, flags: &Snapshot) -> bool {
        let won = |f: &u32| *f >= MISSIONS && *f % PER_MISSION == WON;
        let won = flags.set_flags().into_iter().find(won);
        // A save can be loaded with the flag of its last win still on.
        let new = won.is_some() && won != self.last && Place::of(row) == Place::Story;
        self.last = won;
        new
    }
}

/// Whether any mission has the flag of one event on, and those of the others off.
fn any(flags: &Snapshot, on: u32, off: &[u32]) -> bool {
    flags
        .set_flags()
        .iter()
        .filter(|f| **f >= MISSIONS && **f % PER_MISSION == on)
        .any(|f| off.iter().all(|event| !flags.is_set(f - on + event)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_row_has_one_place() {
        let rows = |place| (-5..10_000).filter(|row| Place::of(*row) == place).collect::<Vec<_>>();
        assert_eq!(rows(Place::None), Vec::from_iter(-5..0));
        assert_eq!(rows(Place::Story), Vec::from_iter(1..9000));
        assert_eq!(rows(Place::Garage), [GARAGE]);
        assert_eq!(rows(Place::Arena), Vec::from_iter(9400..9500));
    }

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
    fn notices_each_story_win_once() {
        let mut wins = Wins::new();
        let mut update = |row, events: &[u32]| wins.update(row, &Snapshot::of(events));
        assert!(!update(4030, &[2_106_405_401]));
        assert!(update(4030, &[2_106_405_403]));
        assert!(!update(4030, &[2_106_405_403, 2_106_405_404]), "same win");
        assert!(!update(4200, &[2_108_605_401]), "no garage in between");
        assert!(update(4200, &[2_108_605_403]));
        assert!(!update(9001, &[2_108_605_403]) && !update(9001, &[]));
        assert!(update(4200, &[2_108_605_403]), "the same mission again");
        assert!(!update(-1, &[]));
    }

    #[test]
    fn losing_training_and_loading_are_no_wins() {
        let mut wins = Wins::new();
        for (row, flag) in [(2050, 2_102_605_413), (9200, 2_109_005_403), (9001, 2_102_605_403)] {
            assert!(!wins.update(row, &Snapshot::of(&[flag])));
        }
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
