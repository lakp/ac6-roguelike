//! Which of the windows that pause a mission may open: the pause menu and the failure menu look the same
//! to the game, and only differ in who asks for them.

use crate::start::FIRST_MISSION;
use std::ops::Range;
use std::time::{Duration, Instant};

/// Rows of story missions in `MissionParam`.
pub const STORY: Range<i32> = 1..9000;
/// Rows of arena fights.
pub const ARENA: Range<i32> = 9400..9500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Opening {
    /// The window opens as usual.
    Allow,
    /// The game is told that it was closed.
    Refuse,
    /// The same, and photo mode is to open in its place.
    Photo,
    /// It does not open yet.
    Wait,
}

/// A failure menu that the game has asked for, and that has not opened yet.
#[derive(Clone, Copy, Debug)]
struct Failure {
    row: Option<i32>,
    asked: Instant,
    hidden: bool,
}

/// What the button for the pause menu does during missions and arena fights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PauseButton {
    #[default]
    Nothing,
    PhotoMode,
    /// As in the unmodded game.
    PauseMenu,
}

/// Decides about each window when it is about to open.
#[derive(Clone, Copy, Debug)]
pub struct Gate {
    button: PauseButton,
    failure: Option<Failure>,
}

impl Gate {
    pub const fn new(button: PauseButton) -> Self {
        Self { button, failure: None }
    }

    /// The game has asked for the failure menu. It is `hidden` if the story is about to begin anew.
    pub fn failure_menu(&mut self, row: Option<i32>, hidden: bool, now: Instant) {
        self.failure = Some(Failure {
            row,
            asked: now,
            hidden,
        });
    }

    /// Has to be called for a window that is about to open, and again in each frame it has to wait. `row` is
    /// that of the current mission in `MissionParam`.
    pub fn open(&mut self, row: Option<i32>, now: Instant) -> Opening {
        /// A new start gets the player out of a fight sooner. If it does not come, the menu is the way out.
        const HIDDEN: Duration = Duration::from_secs(8);
        /// A menu opens in the frame after it was asked for, unless others are in the way.
        const EXPECTED: Duration = Duration::from_secs(12);
        if let Some(failure) = self.failure {
            let age = now.duration_since(failure.asked);
            let here = failure.row == row;
            if failure.hidden && here && age < HIDDEN {
                return Opening::Wait;
            }
            self.failure = None;
            if age < EXPECTED && here {
                return Opening::Allow;
            }
            if age < EXPECTED && failure.hidden {
                // The player is on the way to the garage.
                return Opening::Refuse;
            }
        }
        match row {
            Some(row) if blocked(row) => match self.button {
                PauseButton::Nothing => Opening::Refuse,
                PauseButton::PhotoMode => Opening::Photo,
                PauseButton::PauseMenu => Opening::Allow,
            },
            _ => Opening::Allow,
        }
    }
}

/// Whether the pause menu is kept from opening there. Nothing is at stake in the first mission.
fn blocked(row: i32) -> bool {
    ARENA.contains(&row) || (STORY.contains(&row) && row != FIRST_MISSION)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Opening::*;

    const MISSION: Option<i32> = Some(5020);
    const FIGHT: Option<i32> = Some(9410);
    /// What the button does where the pause menu is blocked.
    const BUTTONS: [(PauseButton, Opening); 3] = [
        (PauseButton::Nothing, Refuse),
        (PauseButton::PhotoMode, Photo),
        (PauseButton::PauseMenu, Allow),
    ];

    #[test]
    fn blocks_the_pause_menu_where_it_matters() {
        let now = Instant::now();
        let rows = [
            MISSION,
            FIGHT,
            Some(FIRST_MISSION),
            Some(9001),
            Some(9201),
            Some(-1),
            None,
        ];
        for (button, there) in BUTTONS {
            let mut gate = Gate::new(button);
            let expected = [there, there, Allow, Allow, Allow, Allow, Allow];
            assert_eq!(rows.map(|row| gate.open(row, now)), expected, "{button:?}");
        }
    }

    #[test]
    fn lets_the_failure_menu_open_once() {
        let now = Instant::now();
        let mut gate = Gate::new(PauseButton::PhotoMode);
        gate.failure_menu(MISSION, false, now);
        assert_eq!(gate.open(MISSION, now), Allow);
        assert_eq!(gate.open(MISSION, now), Photo, "that is the pause menu");
        gate.failure_menu(MISSION, false, now);
        assert_eq!(gate.open(Some(5030), now), Photo, "it never opened");
        gate.failure_menu(MISSION, false, now);
        assert_eq!(gate.open(MISSION, now + Duration::from_secs(60)), Photo, "long ago");
    }

    #[test]
    fn hides_the_failure_menu_on_the_way_to_a_new_start() {
        let now = Instant::now();
        for (button, there) in BUTTONS {
            let mut gate = Gate::new(button);
            gate.failure_menu(FIGHT, true, now);
            assert_eq!(gate.open(FIGHT, now), Wait);
            assert_eq!(gate.open(FIGHT, now + Duration::from_secs(4)), Wait);
            let mut left = gate;
            assert_eq!(left.open(Some(9001), now + Duration::from_secs(5)), Refuse);
            let next = left.open(MISSION, now + Duration::from_secs(6));
            assert_eq!(next, there, "that is the pause menu");
            let mut unseen = gate;
            let next = unseen.open(MISSION, now + Duration::from_secs(60));
            assert_eq!(next, there, "it went with the fight");
            assert_eq!(
                gate.open(FIGHT, now + Duration::from_secs(9)),
                Allow,
                "the new start did not come"
            );
        }
    }
}
