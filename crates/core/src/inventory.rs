//! The player's inventory list.

use crate::item::ItemId;
use crate::memory::{Memory, u32_at};
use std::collections::BTreeMap;

const PLAYER_GAME_DATA: u64 = 0x8;
const INVENTORY: u64 = 0x600;
const LIST: u64 = INVENTORY + 0x10;
const COUNT: u64 = INVENTORY + 0x18;
const TAIL_INDEX: u64 = INVENTORY + 0x1C;
const ENTRY_SIZE: usize = 0x10;
const MAX_ENTRIES: i32 = 20_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub count: i32,
    pub tail_index: i32,
    /// Total quantity held of each item.
    pub items: BTreeMap<ItemId, i64>,
}

impl Inventory {
    /// `None` if the data is not there or does not look like an inventory.
    pub fn read(mem: &impl Memory, game_data_man: u64) -> Option<Self> {
        let player = mem.ptr(game_data_man + PLAYER_GAME_DATA)?;
        let list = mem.ptr(player + LIST)?;
        let count = mem.i32(player + COUNT)?;
        let tail_index = mem.i32(player + TAIL_INDEX)?;
        if !(0..=MAX_ENTRIES).contains(&count) {
            return None;
        }
        let raw = mem.bytes(list, count as usize * ENTRY_SIZE)?;
        let mut items = BTreeMap::new();
        for e in raw.as_chunks::<ENTRY_SIZE>().0 {
            let (handle, id, quantity) = (u32_at(e, 0)?, u32_at(e, 4)?, u32_at(e, 8)?);
            if handle != 0 && id != 0 && id != u32::MAX && quantity != 0 {
                *items.entry(ItemId(id)).or_default() += i64::from(quantity);
            }
        }
        Some(Self {
            count,
            tail_index,
            items,
        })
    }

    /// Items whose quantity changed, as (item, old, new).
    pub fn changes_since(&self, old: &Self) -> Vec<(ItemId, i64, i64)> {
        let get = |inv: &Self, id| inv.items.get(id).copied().unwrap_or(0);
        let ids: std::collections::BTreeSet<_> = self.items.keys().chain(old.items.keys()).collect();
        ids.into_iter()
            .map(|id| (*id, get(old, id), get(self, id)))
            .filter(|(_, was, now)| was != now)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::{BASE, FakeMemory};

    fn with_items(items: &[(u32, i32, i32)]) -> FakeMemory {
        let mut m = FakeMemory::new(0x1000);
        m.put_ptr(0x8, 0x100);
        m.put_ptr(0x100 + 0x610, 0x900);
        m.put_i32(0x100 + 0x618, items.len() as i32);
        for (i, (handle, id, n)) in items.iter().enumerate() {
            let at = 0x900 + i * 0x10;
            m.put_i32(at, *handle as i32);
            m.put_i32(at + 4, *id);
            m.put_i32(at + 8, *n);
        }
        m
    }

    #[test]
    fn reads_and_diffs() {
        let a = Inventory::read(&with_items(&[(1, 10_010_100, 1), (0, 5, 1), (2, -1, 1)]), BASE).unwrap();
        assert_eq!(a.items, BTreeMap::from([(ItemId(10_010_100), 1)]));
        let b = Inventory::read(&with_items(&[(1, 10_010_100, 2), (3, 20_080_000, 1)]), BASE).unwrap();
        assert_eq!(
            b.changes_since(&a),
            [(ItemId(10_010_100), 1, 2), (ItemId(20_080_000), 0, 1)]
        );
    }

    #[test]
    fn rejects_nonsense() {
        let mut m = with_items(&[]);
        m.put_i32(0x100 + 0x618, i32::MAX);
        assert!(Inventory::read(&m, BASE).is_none());
        assert!(Inventory::read(&FakeMemory::new(0x20), BASE).is_none());
    }
}
