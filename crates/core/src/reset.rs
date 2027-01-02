//! When a run is over: after an ending or a death.

use crate::mission::Place;
use std::time::{Duration, Instant};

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
        let story = Place::of(row) == Place::Story;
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
    /// Whether it was reported as stuck.
    stuck: bool,
    /// Whether it was asked for a second time.
    retried: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Waiting,
    /// The player is still in the mission, long after they should have left it. Reported once, and not after a
    /// retry: then they may still be looking at the results.
    Stuck,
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
            stuck: false,
            retried: false,
        }
    }

    /// Asks for it again, once, if it should have come by now. It has not if the count of playthroughs, which is
    /// `playthrough` now, is still the old one. Returns whether the game is to be asked.
    pub fn retry(&mut self, playthrough: Option<i32>, now: Instant) -> bool {
        if self.retried || playthrough != Some(self.playthrough) {
            return false;
        }
        *self = Self {
            retried: true,
            ..Self::new(self.playthrough, now)
        };
        true
    }

    /// Whether the results are to stay closed: a death has none, and gives no COAM. After a retry they may open, in
    /// case the game cannot go on without them.
    pub fn hides_results(&self) -> bool {
        !self.retried
    }

    pub fn update(&mut self, row: i32, playthrough: i32, now: Instant) -> Progress {
        /// The garage's row comes right after the count. Its state machine starts 0.8 s later.
        const SETTLE: Duration = Duration::from_millis(300);
        /// There is no row for a moment on the way. At the title screen there is none for longer.
        const TITLE: Duration = Duration::from_secs(5);
        /// Leaving a mission takes less than 2 s.
        const LEAVING: Duration = Duration::from_secs(8);
        /// The player may have to leave the results first.
        const LONGEST: Duration = Duration::from_secs(300);
        let since = |start: &mut Option<Instant>, on: bool| {
            *start = on.then(|| start.unwrap_or(now));
            start.map(|s| now.duration_since(s)).unwrap_or_default()
        };
        let place = Place::of(row);
        let arrived = place == Place::Garage && playthrough == self.playthrough + 1;
        if since(&mut self.arrived, arrived) >= SETTLE {
            return Progress::Arrived;
        }
        if since(&mut self.nowhere, place == Place::None) >= TITLE || now.duration_since(self.begun) >= LONGEST {
            return Progress::Failed;
        }
        let late = place == Place::Story && now.duration_since(self.begun) >= LEAVING && !self.retried;
        if late && !std::mem::replace(&mut self.stuck, true) {
            return Progress::Stuck;
        }
        Progress::Waiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::GARAGE;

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
        let stays = restart(&[(0, 5020, 1), (7900, 5020, 1), (8000, 5020, 1), (9000, 5020, 1)]);
        assert_eq!(stays, [Waiting, Waiting, Stuck, Waiting]);
        let fight = restart(&[(0, 9410, 1), (9000, 9410, 1)]);
        assert_eq!(fight, [Waiting; 2], "its failure menu opens by then");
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

    #[test]
    fn asks_again_only_once() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut restart = Restart::new(1, start);
        assert!(restart.hides_results());
        assert!(!restart.retry(Some(2), at(5000)), "it is on its way");
        assert!(!restart.retry(None, at(5000)));
        assert_eq!(restart.update(5020, 1, at(8000)), Progress::Stuck);
        assert!(restart.retry(Some(1), at(8100)));
        assert!(!restart.hides_results());
        assert!(!restart.retry(Some(1), at(9000)));
        assert_eq!(restart.update(5020, 1, at(60_000)), Progress::Waiting, "at the results");
        assert_eq!(restart.update(GARAGE, 2, at(61_000)), Progress::Waiting);
        assert_eq!(restart.update(GARAGE, 2, at(61_300)), Progress::Arrived);
        assert_eq!(restart.playthrough, 1);
    }
}
