//! The player's inventory list.

use crate::item::ItemId;
use crate::memory::{Memory, u32_at};
use std::collections::BTreeMap;
use std::fmt;

pub(crate) const PLAYER_GAME_DATA: u64 = 0x8;
/// Where in `PlayerGameData` the inventory is, `EquipInventoryData`.
pub(crate) const INVENTORY: u64 = 0x600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreadable(pub(crate) String);

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A place in the inventory that holds an item.
pub(crate) struct Entry {
    /// The number of the place.
    pub index: u32,
    pub address: u64,
    pub item: ItemId,
    pub quantity: u32,
}

/// What the player has, in the order of the places. `player` is the address of `PlayerGameData`.
pub(crate) fn entries(mem: &impl Memory, player: u64) -> Result<Vec<Entry>, Unreadable> {
    /// Places before this number are for other things, in another list.
    const FIRST: u64 = INVENTORY + 0x1C;
    /// The list that the game adds to and removes from. It is the one at +0x10.
    const LIST: u64 = INVENTORY + 0x30;
    const LAST: u64 = INVENTORY + 0x70;
    const SIZE: usize = 0x10;
    const MOST: i64 = 20_000;
    /// A handle or an item whose lower 28 bits are all on stands for none.
    const NONE: u32 = 0x0FFF_FFFF;

    let missing = |what: &str| Unreadable(format!("{what} cannot be read"));
    let range = mem.i32(player + FIRST).zip(mem.i32(player + LAST));
    let (first, last) = range.ok_or(missing("the size of the inventory"))?;
    // Places in between can be empty, so the game's count of items says too little.
    let places = (i64::from(last) + 1 - i64::from(first)).max(0);
    let first = u32::try_from(first).ok().filter(|_| places <= MOST);
    let first = first.ok_or_else(|| Unreadable(format!("the inventory has {places} places")))?;
    let list = mem.ptr(player + LIST).ok_or(missing("the inventory"))?;
    let raw = mem
        .bytes(list, places as usize * SIZE)
        .ok_or(missing("the inventory"))?;
    let addresses = (list..).step_by(SIZE);
    let places = (first..).zip(addresses).zip(raw.as_chunks::<SIZE>().0);
    let entry = |((index, address), raw): ((u32, u64), &[u8; SIZE])| {
        let (handle, item, quantity) = (u32_at(raw, 0)?, u32_at(raw, 4)?, u32_at(raw, 8)?);
        let held = handle != 0 && handle & NONE != NONE && item != 0 && item & NONE != NONE && quantity != 0;
        held.then_some(Entry {
            index,
            address,
            item: ItemId(item),
            quantity,
        })
    };
    Ok(places.filter_map(entry).collect())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    /// Total quantity held of each item.
    pub items: BTreeMap<ItemId, i64>,
}

impl Inventory {
    /// `None` if the data is not there or does not look like an inventory.
    pub fn read(mem: &impl Memory, game_data_man: u64) -> Option<Self> {
        let player = mem.ptr(game_data_man + PLAYER_GAME_DATA)?;
        let mut items = BTreeMap::new();
        for entry in entries(mem, player).ok()? {
            *items.entry(entry.item).or_default() += i64::from(entry.quantity);
        }
        Some(Self { items })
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
pub(crate) mod fake {
    use crate::memory::fake::FakeMemory;

    pub const PLAYER: usize = 0x100;
    pub const LIST: usize = 0x1000;
    pub const FIRST: usize = 64;

    /// A player with these in the inventory, as (handle, item, quantity).
    pub fn with_entries(entries: &[(u32, u32, i32)]) -> FakeMemory {
        let mut m = FakeMemory::new(0x2000);
        m.put_ptr(0x8, PLAYER);
        m.put_i32(PLAYER + 0x61C, FIRST as i32);
        m.put_ptr(PLAYER + 0x630, LIST);
        m.put_i32(PLAYER + 0x670, (FIRST + entries.len()) as i32 - 1);
        for (i, (handle, item, quantity)) in entries.iter().enumerate() {
            let at = LIST + i * 0x10;
            m.put_i32(at, *handle as i32);
            m.put_i32(at + 4, *item as i32);
            m.put_i32(at + 8, *quantity);
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::fake::{PLAYER, with_entries};
    use super::*;
    use crate::memory::fake::{BASE, FakeMemory};

    const TURNER: u32 = 10_010_100;
    const OTHER: u32 = 20_080_000;

    #[test]
    fn reads_and_diffs() {
        let a = Inventory::read(&with_entries(&[(1, TURNER, 1)]), BASE).unwrap();
        assert_eq!(a.items, BTreeMap::from([(ItemId(TURNER), 1)]));
        let b = Inventory::read(&with_entries(&[(1, TURNER, 2), (3, OTHER, 1)]), BASE).unwrap();
        assert_eq!(b.changes_since(&a), [(ItemId(TURNER), 1, 2), (ItemId(OTHER), 0, 1)]);
    }

    #[test]
    fn leaves_out_empty_places() {
        let empty = [
            (0, 0, 0),
            (0, OTHER, 1),
            (u32::MAX, OTHER, 1),
            (0x8FFF_FFFF, OTHER, 1),
            (2, 0, 1),
            (2, u32::MAX, 1),
            (2, 0x0FFF_FFFF, 1),
            (2, 0x1FFF_FFFF, 1),
            (2, OTHER, 0),
        ];
        let m = with_entries(&[&[(1, TURNER, 1)], &empty[..], &[(3, TURNER, 1)]].concat());
        let found = entries(&m, BASE + PLAYER as u64).unwrap();
        let found: Vec<_> = found.iter().map(|e| (e.index, e.address - BASE, e.item.0)).collect();
        assert_eq!(found, [(64, 0x1000, TURNER), (74, 0x10A0, TURNER)]);
        assert_eq!(Inventory::read(&m, BASE).unwrap().items, [(ItemId(TURNER), 2)].into());
    }

    #[test]
    fn an_empty_inventory_is_not_an_error() {
        let mut m = with_entries(&[]);
        assert_eq!(Inventory::read(&m, BASE), Some(Inventory::default()));
        m.put_i32(PLAYER + 0x670, -1);
        assert_eq!(Inventory::read(&m, BASE), Some(Inventory::default()));
    }

    #[test]
    fn rejects_nonsense() {
        for (at, number) in [(0x670, i32::MAX), (0x61C, -1), (0x61C, i32::MIN), (0x670, 1000)] {
            let mut m = with_entries(&[]);
            m.put_i32(PLAYER + at, number);
            assert_eq!(Inventory::read(&m, BASE), None, "{at:#x}: {number}");
        }
        assert!(Inventory::read(&FakeMemory::new(0x20), BASE).is_none());
    }
}
