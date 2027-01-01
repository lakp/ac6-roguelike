//! When the parts are reset after an ending, and what finishes that after quitting halfway.

use crate::catalogue;
use crate::inventory::Inventory;
use crate::item::ItemId;
use crate::start;
use std::collections::BTreeSet;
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

/// A reset that is still to be done, and how to recognise the save it is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    playthrough: i32,
    /// The parts the player had at the ending.
    parts: BTreeSet<ItemId>,
    /// Whether the save has been open ever since.
    pub open: bool,
}

const VERSION: &str = "ac6-roguelike reset 1";

fn parts(inventory: &Inventory) -> BTreeSet<ItemId> {
    let items = inventory.items.keys().copied();
    items.filter(|i| catalogue::name(*i).is_some()).collect()
}

impl Pending {
    pub fn new(playthrough: i32, inventory: &Inventory) -> Self {
        Self {
            playthrough,
            parts: parts(inventory),
            open: true,
        }
    }

    /// Whether the player's save is the one to reset. Quitting can come before the reset or after
    /// its first step, which adds the missing parts of the kit.
    pub fn is_for(&self, playthrough: i32, inventory: &Inventory) -> bool {
        let now = parts(inventory);
        let with_kit = || self.parts.iter().copied().chain(start::gear()).collect::<BTreeSet<_>>();
        playthrough == self.playthrough && (self.open || now == self.parts || now == with_kit())
    }

    pub fn to_text(&self) -> String {
        let parts: Vec<_> = self.parts.iter().map(|p| format!("{:08x}", p.0)).collect();
        format!("{VERSION}\n{}\n{}\n", self.playthrough, parts.join(" "))
    }

    /// `None` unless the text is complete.
    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.strip_suffix('\n')?.split('\n');
        if lines.next()? != VERSION {
            return None;
        }
        let playthrough = lines.next()?.parse().ok()?;
        let part = |p| u32::from_str_radix(p, 16).ok().map(ItemId);
        let parts = lines.next()?.split_whitespace().map(part).collect::<Option<_>>()?;
        Some(Self {
            playthrough,
            parts,
            open: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GARAGE: i32 = 9001;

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

    fn owning(items: impl IntoIterator<Item = u32>) -> Inventory {
        Inventory {
            count: 0,
            slots: 0,
            items: items.into_iter().map(|i| (ItemId(i), 1)).collect(),
        }
    }

    #[test]
    fn recognises_the_save_after_quitting() {
        const REPAIR_KIT: u32 = 0x4000_0019;
        let weapons = [10_010_100, 30_270_000];
        let pending = Pending::new(1, &owning(weapons.into_iter().chain([REPAIR_KIT])));
        assert!(pending.is_for(1, &owning([])), "the same session");
        let read = Pending::parse(&pending.to_text()).unwrap();
        assert!(!read.open);
        assert!(read.is_for(1, &owning(weapons)), "before the reset");
        let kit = start::gear().map(|p| p.0);
        assert!(
            read.is_for(1, &owning(weapons.into_iter().chain(kit))),
            "after its first step"
        );
        assert!(!read.is_for(0, &owning(weapons)), "saved before the ending");
        assert!(!read.is_for(1, &owning(weapons.into_iter().take(1))), "another save");
        let kit = start::gear().map(|p| p.0);
        assert!(!read.is_for(1, &owning(kit)), "done");
    }

    #[test]
    fn rejects_an_incomplete_file() {
        let text = Pending::new(2, &owning([10_010_100])).to_text();
        assert!(Pending::parse(&text).is_some());
        assert!((0..text.len()).all(|end| Pending::parse(&text[..end]).is_none()));
        assert!(Pending::parse(&text.replace("reset 1", "reset 2")).is_none());
    }
}
