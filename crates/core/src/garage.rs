//! Tells when the player can use the garage: that is where they get parts, and where popups may open.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Visit {
    #[default]
    Away,
    /// The story has begun anew. Only the garage's menu shows that the player has arrived.
    Restarted,
    /// A flag says that the player is there, since then. Their menu was not seen to open yet.
    Here(Instant),
    /// The garage's menu opened then.
    Menu(Instant),
}

/// Follows the player's visits to the garage.
#[derive(Clone, Copy, Debug, Default)]
pub struct Garage {
    visit: Visit,
    /// Whether it was reported that popups wait for too long.
    overdue: bool,
}

impl Garage {
    /// The story has begun anew, and the player is on the way there.
    pub fn restarted(&mut self) {
        self.visit = Visit::Restarted;
    }

    /// The garage's menu has just opened.
    pub fn menu_opened(&mut self, now: Instant) {
        self.visit = Visit::Menu(now);
    }

    /// `here` is whether the flag for the garage is on. Returns whether the player has just arrived.
    pub fn update(&mut self, here: bool, now: Instant) -> bool {
        /// The flag can come on this long after the menu opens.
        const LAG: Duration = Duration::from_secs(2);
        match (self.visit, here) {
            (Visit::Away, true) => {
                self.visit = Visit::Here(now);
                return true;
            }
            (Visit::Here(_), false) => self.visit = Visit::Away,
            (Visit::Menu(since), false) if now.duration_since(since) >= LAG => self.visit = Visit::Away,
            _ => {}
        }
        false
    }

    /// Whether the player can use the garage.
    pub fn is_open(&self, now: Instant) -> bool {
        /// If the menu was not recognised, wait this long for it.
        const SETTLE: Duration = Duration::from_secs(3);
        match self.visit {
            Visit::Away | Visit::Restarted => false,
            Visit::Here(since) => now.duration_since(since) > SETTLE,
            Visit::Menu(_) => true,
        }
    }

    /// Whether popups wait for too long, which is only reported once.
    pub fn newly_overdue(&mut self, popups_wait: bool, now: Instant) -> bool {
        const OVERDUE: Duration = Duration::from_secs(10);
        let stay = match self.visit {
            Visit::Away | Visit::Restarted => Duration::ZERO,
            Visit::Here(since) | Visit::Menu(since) => now.duration_since(since),
        };
        let overdue = popups_wait && stay > OVERDUE;
        let before = std::mem::replace(&mut self.overdue, overdue);
        overdue && !before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What happens, at a time in milliseconds.
    enum Event {
        Flag(bool),
        Menu,
        Restart,
    }
    use Event::*;

    /// Returns whether the garage is open after each of these.
    fn open(events: &[(u64, Event)]) -> Vec<bool> {
        let (start, mut garage) = (Instant::now(), Garage::default());
        let step = |(at, event): &(u64, Event)| {
            let now = start + Duration::from_millis(*at);
            match event {
                Flag(here) => _ = garage.update(*here, now),
                Menu => garage.menu_opened(now),
                Restart => garage.restarted(),
            }
            garage.is_open(now)
        };
        events.iter().map(step).collect()
    }

    #[test]
    fn opens_with_its_menu() {
        let flag_first = [(0, Flag(true)), (900, Flag(true)), (1000, Menu), (1250, Flag(true))];
        assert_eq!(open(&flag_first), [false, false, true, true]);
        let menu_first = [(0, Menu), (1900, Flag(false)), (1950, Flag(true)), (9000, Flag(true))];
        assert_eq!(open(&menu_first), [true; 4]);
        let no_flag = [(0, Menu), (1900, Flag(false)), (2000, Flag(false))];
        assert_eq!(open(&no_flag), [true, true, false]);
    }

    #[test]
    fn opens_without_its_menu_after_a_while() {
        let unseen = [(0, Flag(true)), (3000, Flag(true)), (3100, Flag(true))];
        assert_eq!(open(&unseen), [false, false, true]);
        let left = [
            (0, Flag(true)),
            (2000, Flag(false)),
            (2500, Flag(true)),
            (4000, Flag(true)),
        ];
        assert_eq!(open(&left), [false; 4], "a new visit");
    }

    #[test]
    fn closes_when_the_player_leaves() {
        let sortie = [(0, Menu), (5000, Flag(true)), (5250, Flag(false)), (5500, Flag(false))];
        assert_eq!(open(&sortie), [true, true, false, false]);
    }

    #[test]
    fn waits_for_the_menu_after_a_new_start() {
        let flag_only = [(0, Menu), (10, Restart), (250, Flag(true)), (60_000, Flag(true))];
        assert_eq!(open(&flag_only), [true, false, false, false]);
        let with_menu = [(0, Restart), (250, Flag(false)), (500, Flag(true)), (900, Menu)];
        assert_eq!(open(&with_menu), [false, false, false, true]);
    }

    #[test]
    fn tells_of_an_arrival_once() {
        let (now, mut garage) = (Instant::now(), Garage::default());
        assert!(!garage.update(false, now));
        assert!(garage.update(true, now) && !garage.update(true, now));
        garage.menu_opened(now);
        assert!(!garage.update(true, now));
    }

    #[test]
    fn tells_once_that_popups_wait() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut garage = Garage::default();
        assert!(!garage.newly_overdue(true, at(20)), "not in the garage");
        garage.menu_opened(start);
        assert!(!garage.newly_overdue(true, at(10)));
        assert!(!garage.newly_overdue(false, at(11)));
        assert!(garage.newly_overdue(true, at(11)));
        assert!(!garage.newly_overdue(true, at(12)), "reported already");
        assert!(!garage.newly_overdue(false, at(13)));
        assert!(garage.newly_overdue(true, at(14)), "another one");
    }
}
