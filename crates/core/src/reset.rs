//! When a run is over: after an ending, a death, or a mission that was given up.

use crate::start::FIRST_MISSION;
use std::time::{Duration, Instant};

/// Row of the garage in `MissionParam`.
pub const GARAGE: i32 = 9001;

/// Notices an ending: the count of playthroughs goes up right after a story mission was won.
///
/// Loading a save raises the count too, but from the title screen.
#[derive(Clone, Copy, Debug, Default)]
pub struct Endings {
    last: Option<Seen>,
}

/// What was true in a story mission.
#[derive(Clone, Copy, Debug)]
struct Seen {
    playthrough: i32,
    won: bool,
    at: Instant,
}

impl Endings {
    /// `row` is that of the current mission in `MissionParam`, and `won` whether a mission is won.
    /// Returns the new playthrough if one has just begun.
    pub fn update(&mut self, row: i32, playthrough: i32, won: bool, now: Instant) -> Option<i32> {
        /// The next playthrough begins at once. Quitting and loading a save takes longer.
        const SOON: Duration = Duration::from_secs(3);
        let story = (1..9000).contains(&row);
        if let Some(last) = self.last {
            let soon = now.duration_since(last.at) < SOON;
            if soon && playthrough == last.playthrough + 1 && (last.won || (story && won)) {
                self.last = None;
                return Some(playthrough);
            }
        }
        if story {
            self.last = Some(Seen {
                playthrough,
                won,
                at: now,
            });
        }
        None
    }
}

/// Notices when the player gives up a story mission.
#[derive(Clone, Copy, Debug, Default)]
pub struct Abandoned {
    /// The story mission the player was last seen in, and whether it was won.
    last: Option<(i32, bool)>,
}

impl Abandoned {
    /// Takes the same as [`Endings::update`]. Returns the mission that was given up, if one just was:
    /// the player is in the garage without having won it.
    pub fn update(&mut self, row: i32, won: bool) -> Option<i32> {
        let last = self.last.take();
        if (1..9000).contains(&row) {
            let before = last.is_some_and(|(mission, won)| mission == row && won);
            self.last = Some((row, won || before));
            return None;
        }
        last.filter(|(mission, won)| row == GARAGE && !won && *mission != FIRST_MISSION)
            .map(|l| l.0)
    }
}

/// A new start of the story that has been asked of the game. The game counts it as the next playthrough.
#[derive(Clone, Copy, Debug)]
pub struct Restart {
    /// The count of playthroughs before, which is to be kept.
    pub playthrough: i32,
    begun: Instant,
    /// Since when the player has been in the garage with the new count.
    arrived: Option<Instant>,
    /// Since when no mission has been loaded.
    nowhere: Option<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Waiting,
    /// The story has begun anew. The count of playthroughs can be put back.
    Arrived,
    /// It will not come any more.
    Failed,
}

impl Restart {
    pub fn new(playthrough: i32, now: Instant) -> Self {
        Self {
            playthrough,
            begun: now,
            arrived: None,
            nowhere: None,
        }
    }

    pub fn update(&mut self, row: i32, playthrough: i32, now: Instant) -> Progress {
        /// The garage's row comes right after the count. Its state machine starts 0.8 s later.
        const SETTLE: Duration = Duration::from_millis(300);
        /// There is no row for a moment on the way. At the title screen there is none for longer.
        const TITLE: Duration = Duration::from_secs(5);
        /// The player may have to leave the results first.
        const LONGEST: Duration = Duration::from_secs(300);
        let since = |start: &mut Option<Instant>, on: bool| {
            *start = on.then(|| start.unwrap_or(now));
            start.map(|s| now.duration_since(s)).unwrap_or_default()
        };
        let arrived = row == GARAGE && playthrough == self.playthrough + 1;
        if since(&mut self.arrived, arrived) >= SETTLE {
            return Progress::Arrived;
        }
        if since(&mut self.nowhere, row < 0) >= TITLE || now.duration_since(self.begun) >= LONGEST {
            return Progress::Failed;
        }
        Progress::Waiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives these one after another, each with the time in milliseconds.
    fn endings(seen: &[(u64, i32, i32, bool)]) -> Vec<i32> {
        let (start, mut endings) = (Instant::now(), Endings::default());
        let update = |s: &(u64, i32, i32, bool)| endings.update(s.1, s.2, s.3, start + Duration::from_millis(s.0));
        seen.iter().filter_map(update).collect()
    }

    #[test]
    fn notices_an_ending() {
        // As recorded: the count goes up before or together with the mission's row.
        let won = [(0, 6000, 0, false), (250, 6000, 0, true)];
        let with = |rest: &[_]| endings(&[&won[..], rest].concat());
        assert_eq!(with(&[(500, 6000, 1, true), (750, GARAGE, 1, false)]), [1]);
        assert_eq!(with(&[(500, -1, 1, false), (750, GARAGE, 1, false)]), [1]);
        assert_eq!(with(&[(500, -1, 0, false), (750, -1, 1, false)]), [1]);
        assert_eq!(with(&[(500, GARAGE, 1, false)]), [1]);
        assert_eq!(endings(&[(0, 6000, 3, true), (250, GARAGE, 4, false)]), [4]);
    }

    #[test]
    fn loading_a_save_is_no_ending() {
        assert!(endings(&[(0, -1, 0, false), (250, -1, 1, false), (500, GARAGE, 1, false)]).is_empty());
        let quit = [(0, 4030, 0, true), (250, -1, 0, false), (9000, -1, 1, false)];
        assert!(endings(&quit).is_empty(), "another save, later");
        let back = [(0, 4030, 1, true), (250, -1, 0, false), (500, -1, 1, false)];
        assert!(endings(&back).is_empty(), "the same save");
        let lost = [(0, 4030, 0, false), (250, -1, 1, false)];
        assert!(endings(&lost).is_empty(), "the mission was not won");
        let next = [(0, 4030, 0, true), (250, GARAGE, 0, false), (500, 4040, 0, false)];
        assert!(endings(&next).is_empty(), "no new playthrough");
    }

    #[test]
    fn notices_a_mission_given_up() {
        let given_up = |seen: &[(i32, bool)]| {
            let mut abandoned = Abandoned::default();
            let missions = seen.iter().filter_map(|(row, won)| abandoned.update(*row, *won));
            missions.collect::<Vec<_>>()
        };
        assert_eq!(
            given_up(&[(GARAGE, false), (5020, false), (GARAGE, false), (GARAGE, false)]),
            [5020]
        );
        assert!(
            given_up(&[(5020, false), (5020, true), (GARAGE, false)]).is_empty(),
            "won"
        );
        assert!(
            given_up(&[(5020, true), (5020, false), (GARAGE, false)]).is_empty(),
            "won, and its flag is off already"
        );
        assert_eq!(
            given_up(&[(5020, true), (5030, false), (GARAGE, false)]),
            [5030],
            "the one after it"
        );
        assert!(
            given_up(&[(5020, false), (-1, false), (GARAGE, false)]).is_empty(),
            "quit, or a new story"
        );
        assert!(given_up(&[(9410, false), (GARAGE, false)]).is_empty(), "the arena");
        assert!(given_up(&[(FIRST_MISSION, false), (GARAGE, false)]).is_empty());
    }

    /// Gives these to a restart from playthrough 1, and returns what it says each time.
    fn restart(seen: &[(u64, i32, i32)]) -> Vec<Progress> {
        let start = Instant::now();
        let mut restart = Restart::new(1, start);
        let update = |s: &(u64, i32, i32)| restart.update(s.1, s.2, start + Duration::from_millis(s.0));
        seen.iter().map(update).collect()
    }

    #[test]
    fn follows_a_restart() {
        use Progress::*;
        let seen = restart(&[
            (0, 5020, 1),
            (900, -1, 2),
            (1500, GARAGE, 2),
            (1700, GARAGE, 2),
            (1800, GARAGE, 2),
        ]);
        assert_eq!(seen, [Waiting, Waiting, Waiting, Waiting, Arrived]);
        let from_garage = restart(&[
            (0, GARAGE, 1),
            (900, GARAGE, 2),
            (930, -1, 2),
            (1500, GARAGE, 2),
            (1800, GARAGE, 2),
        ]);
        assert_eq!(from_garage, [Waiting, Waiting, Waiting, Waiting, Arrived]);
        assert_eq!(
            restart(&[(0, GARAGE, 1), (299_000, GARAGE, 1), (300_000, GARAGE, 1)]),
            [Waiting, Waiting, Failed]
        );
        assert_eq!(
            restart(&[(0, 5020, 1), (1000, -1, 0), (6000, -1, 0)]),
            [Waiting, Waiting, Failed],
            "quit"
        );
    }
}
