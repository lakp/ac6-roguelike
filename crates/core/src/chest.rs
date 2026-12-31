//! What a chest holds, and how its parts are replaced.

use crate::item::ItemId;
use crate::pool;

/// A lot has room for this many entries.
const ROOM: usize = 6;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub item: u32,
    pub quantity: i32,
    /// Handed on by the game, meaning unknown.
    pub unknown: i32,
}

/// What the game hands out when a chest is opened, as it keeps it in memory.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lot {
    count: u32,
    entries: [Entry; ROOM],
}

/// A lot with random parts instead of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replaced {
    pub lot: Lot,
    pub removed: Vec<ItemId>,
    pub added: Vec<ItemId>,
    /// Parts that did not fit.
    pub left: u32,
}

impl Lot {
    pub fn new(entries: &[Entry]) -> Self {
        let mut lot = Self::default();
        for (to, from) in lot.entries.iter_mut().zip(entries) {
            *to = *from;
            lot.count += 1;
        }
        lot
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries[..ROOM.min(self.count as usize)]
    }

    /// Replaces all parts of the lot with `parts` new ones. `draw` picks each, given those already
    /// picked. `None` if there is no part to replace.
    pub fn replace(&self, parts: u32, mut draw: impl FnMut(&[ItemId]) -> Option<ItemId>) -> Option<Replaced> {
        let is_replaced = |e: &Entry| pool::is_replaced(ItemId(e.item));
        if self.count as usize > ROOM {
            return None;
        }
        let unknown = self.entries().iter().find(|e| is_replaced(e))?.unknown;
        let (removed, mut entries): (Vec<_>, Vec<_>) = self.entries().iter().partition(|e| is_replaced(e));
        let (mut added, mut left) = (Vec::new(), parts);
        while left > 0 && entries.len() < ROOM {
            let Some(part) = draw(&added) else {
                left = 0;
                break;
            };
            added.push(part);
            entries.push(Entry {
                item: part.0,
                quantity: 1,
                unknown,
            });
            left -= 1;
        }
        Some(Replaced {
            lot: Self::new(&entries),
            removed: removed.iter().map(|e| ItemId(e.item)).collect(),
            added,
            left,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEBULA: u32 = 10_150_200;
    const LOG: u32 = 0x40C6_B308;
    const SNA: u32 = 30_270_000;

    fn lot(items: &[u32]) -> Lot {
        let entry = |item: &u32| Entry {
            item: *item,
            quantity: 1,
            unknown: 9,
        };
        Lot::new(&items.iter().map(entry).collect::<Vec<_>>())
    }

    /// Parts with rising numbers.
    fn next(drawn: &[ItemId]) -> Option<ItemId> {
        Some(ItemId(100 + drawn.len() as u32))
    }

    #[test]
    fn has_the_size_the_game_copies() {
        assert_eq!(size_of::<Lot>(), 0x4C);
    }

    #[test]
    fn replaces_only_the_part() {
        let new = lot(&[LOG, NEBULA]).replace(1, next).unwrap();
        assert_eq!(new.lot, lot(&[LOG, 100]));
        assert_eq!((new.removed, new.added), (vec![ItemId(NEBULA)], vec![ItemId(100)]));
        assert_eq!(new.left, 0);
    }

    #[test]
    fn leaves_other_chests_alone() {
        for items in [&[][..], &[LOG], &[SNA]] {
            assert_eq!(lot(items).replace(1, next), None);
        }
        let mut broken = lot(&[NEBULA]);
        broken.count = 7;
        assert_eq!(broken.replace(1, next), None);
    }

    #[test]
    fn zero_empties_it() {
        assert_eq!(lot(&[NEBULA]).replace(0, next).unwrap().lot, lot(&[]));
        assert_eq!(lot(&[LOG, NEBULA]).replace(0, next).unwrap().lot, lot(&[LOG]));
    }

    #[test]
    fn says_what_did_not_fit() {
        let new = lot(&[LOG, NEBULA]).replace(8, next).unwrap();
        assert_eq!(new.lot, lot(&[LOG, 100, 101, 102, 103, 104]));
        assert_eq!(new.left, 3);
        let new = lot(&[NEBULA]).replace(8, |_| None).unwrap();
        assert_eq!((new.lot, new.left), (lot(&[]), 0), "every part is owned");
    }
}
