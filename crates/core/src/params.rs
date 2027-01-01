//! Param tables as the running game holds them.

use crate::item::{Category, ItemId};
use crate::memory::{Memory, u32_at, u64_at};
use std::collections::{BTreeMap, BTreeSet};

/// Every loaded table, by name, with the address of its data.
#[derive(Clone, Debug, Default)]
pub struct Tables(BTreeMap<String, u64>);

impl Tables {
    /// `repository` holds a vector of table resources at +0x18.
    pub fn read(mem: &impl Memory, repository: u64) -> Option<Self> {
        let begin = mem.ptr(repository + 0x18)?;
        let end = mem.ptr(repository + 0x20)?;
        let bytes = end
            .checked_sub(begin)
            .filter(|n| n % 8 == 0 && (8..=8 * 4096).contains(n))?;
        let list = mem.bytes(begin, bytes as usize)?;
        let tables: BTreeMap<_, _> = list
            .as_chunks::<8>()
            .0
            .iter()
            .filter_map(|p| {
                let res = u64_at(p, 0).filter(|&p| p != 0)?;
                let data = mem.ptr(mem.ptr(res + 0x80)? + 0x80)?;
                Some((wide_string(mem, res + 0x18)?, data))
            })
            .collect();
        (!tables.is_empty()).then_some(Self(tables))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Row IDs and data addresses, in table order.
    pub fn rows(&self, mem: &impl Memory, table: &str) -> Option<Vec<(u32, u64)>> {
        let base = *self.0.get(table)?;
        let count = mem.bytes(base + 0x0A, 2)?;
        let count = usize::from(u16::from_le_bytes([count[0], count[1]]));
        let index = mem.bytes(base + 0x40, count * 0x18)?;
        index
            .as_chunks::<0x18>()
            .0
            .iter()
            .map(|r| Some((u32_at(r, 0)?, base.checked_add(u64_at(r, 8)?)?)))
            .collect()
    }

    /// Rows that hold one of these numbers: the table, the row's ID, where in it, and the number.
    pub fn search(&self, mem: &impl Memory, numbers: &BTreeSet<i32>) -> Vec<(String, u32, usize, i32)> {
        /// The last row's length is not known unless there is another.
        const SHORTEST: u64 = 0x10;
        const LONGEST: u64 = 0x1000;
        let mut found = Vec::new();
        for name in self.0.keys() {
            let rows = self.rows(mem, name).unwrap_or_default();
            let length = rows.windows(2).filter_map(|w| w[1].1.checked_sub(w[0].1)).min();
            let length = length.unwrap_or(SHORTEST).min(LONGEST) as usize;
            for (id, at) in rows {
                let Some(bytes) = mem.bytes(at, length) else { continue };
                let words = bytes.as_chunks::<4>().0.iter().enumerate();
                let hits = words.map(|(i, w)| (4 * i, i32::from_le_bytes(*w)));
                let hits = hits.filter(|(_, number)| numbers.contains(number));
                found.extend(hits.map(|(offset, number)| (name.clone(), id, offset, number)));
            }
        }
        found
    }
}

/// UTF-16 string with the small-string optimisation: length at +0x10, and the
/// characters inline when there are at most seven.
fn wide_string(mem: &impl Memory, at: u64) -> Option<String> {
    let len = mem.u64(at + 0x10).filter(|n| (1..=128).contains(n))?;
    let data = if len > 7 { mem.ptr(at)? } else { at };
    let raw = mem.bytes(data, len as usize * 2)?;
    let units: Vec<_> = raw.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect();
    String::from_utf16(&units).ok()
}

/// A number in a table that has to change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub address: u64,
    pub old: i32,
    pub new: i32,
    /// For the log.
    pub place: String,
}

/// A `GAMEDATA_UNLOCK_PARAM` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unlock {
    pub kind: u32,
    pub reference: u32,
}

impl Unlock {
    pub fn read(mem: &impl Memory, row: u64) -> Option<Self> {
        let b = mem.bytes(row, 8)?;
        Some(Self {
            kind: u32_at(&b, 0)?,
            reference: u32_at(&b, 4)?,
        })
    }
}

/// Address and value of an `NpcParam` row's hit points, if it is an ordinary enemy.
/// Rows with none, or with the 99999 that scripted props use, are left out.
pub fn enemy_hp(mem: &impl Memory, row: u64) -> Option<(u64, u32)> {
    const ENEMY: u8 = 5;
    const STRONG_ENEMY: u8 = 6;
    let team = mem.u8(row + 0x133)?;
    let hp = u32::try_from(mem.i32(row + 0x24)?).ok()?;
    (matches!(team, ENEMY | STRONG_ENEMY) && (2..99_999).contains(&hp)).then_some((row + 0x24, hp))
}

/// Equipment columns of `CharaInitParam`.
pub const LOADOUT: &[(&str, u64, u8)] = &[
    ("right arm", 0x14, 0),
    ("left arm", 0x1C, 0),
    ("right back", 0x38, 0),
    ("left back", 0x34, 0),
    ("head", 0x24, 1),
    ("core", 0x28, 1),
    ("arms", 0x2C, 1),
    ("legs", 0x30, 1),
    ("booster", 0x114, 6),
    ("fcs", 0x158, 7),
    ("generator", 0x154, 5),
];

/// The first item of an `ItemLotParam` row, if it is an AC part.
pub fn lot_part(mem: &impl Memory, row: u64) -> Option<ItemId> {
    let item = u32::try_from(mem.i32(row + 0x4)?).ok()?;
    let id = ItemId::from_lot(mem.u8(row + 0x24)?, item);
    let part = match id.category() {
        Category::Weapon => crate::catalogue::name(id).is_some(),
        Category::Protector | Category::Generator | Category::Booster | Category::Fcs => true,
        _ => false,
    };
    part.then_some(id)
}

#[cfg(test)]
pub(crate) mod fake {
    use crate::memory::fake::FakeMemory;

    /// A row's ID, and some of its numbers with their offsets.
    pub type Row = (i32, &'static [(usize, i32)]);

    /// Puts tables into memory, each with a name.
    pub fn with_tables(tables: &[(&str, &[Row])]) -> FakeMemory {
        const ROW: usize = 0x200;
        let mut m = FakeMemory::new(0x4000);
        m.put_ptr(0x18, 0x100);
        m.put_ptr(0x20, 0x100 + 8 * tables.len());
        for (i, (name, rows)) in tables.iter().enumerate() {
            let (res, text, table) = (0x200 + i * 0x100, 0x600 + i * 0x100, 0x1000 + i * 0x1000);
            m.put_ptr(0x100 + i * 8, res);
            m.put_ptr(res + 0x18, text);
            m.put_i32(res + 0x28, name.len() as i32);
            let utf16: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            m.put(text, &utf16);
            m.put_ptr(res + 0x80, res + 0x10);
            m.put_ptr(res + 0x90, table);
            m.put(table + 0x0A, &[rows.len() as u8]);
            for (n, (id, numbers)) in rows.iter().enumerate() {
                let data = ROW + n * ROW;
                m.put_i32(table + 0x40 + n * 0x18, *id);
                m.put_i32(table + 0x48 + n * 0x18, data as i32);
                for (at, number) in *numbers {
                    m.put_i32(table + data + at, *number);
                }
            }
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::{BASE, FakeMemory};

    #[test]
    fn picks_out_enemies() {
        for (team, hp, enemy) in [
            (5, 470, true),
            (6, 13370, true),
            (3, 1700, false),
            (5, 99_999, false),
            (5, 0, false),
        ] {
            let mut m = FakeMemory::new(0x200);
            m.put_i32(0x24, hp);
            m.put(0x133, &[team]);
            assert_eq!(enemy_hp(&m, BASE), enemy.then_some((BASE + 0x24, hp as u32)));
        }
    }

    #[test]
    fn walks_the_repository() {
        let mut m = FakeMemory::new(0x1000);
        m.put_ptr(0x18, 0x100);
        m.put_ptr(0x20, 0x110);
        for (i, (res, name, table)) in [(0x200, "Lot", 0x800), (0x300, "ItemLotParam", 0x900)]
            .iter()
            .enumerate()
        {
            m.put_ptr(0x100 + i * 8, *res);
            let utf16: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            if name.len() > 7 {
                m.put_ptr(res + 0x18, 0x700);
                m.put(0x700, &utf16);
            } else {
                m.put(res + 0x18, &utf16);
            }
            m.put_i32(res + 0x28, name.len() as i32);
            m.put_ptr(res + 0x80, res + 0x10);
            m.put_ptr(res + 0x90, *table);
        }
        m.put(0x90A, &[1, 0]);
        m.put_i32(0x940, 42);
        m.put_i32(0x948, 0x100);
        m.put_i32(0xA04, 65_000_000);
        m.put(0xA24, &[5]);

        let t = Tables::read(&m, BASE).unwrap();
        assert_eq!(t.len(), 2);
        let rows = t.rows(&m, "ItemLotParam").unwrap();
        assert_eq!(rows, [(42, BASE + 0xA00)]);
        assert_eq!(lot_part(&m, rows[0].1), Some(ItemId(0x53DF_D240)));
        assert_eq!(t.rows(&m, "Lot").unwrap(), []);
        assert!(t.rows(&m, "Missing").is_none());
    }

    #[test]
    fn finds_rows_by_what_they_hold() {
        let m = super::fake::with_tables(&[
            (
                "MenuTexts",
                &[(7, &[(0x10, 21_000)]), (8, &[(0x1FC, 21_001), (0x20, 5)])],
            ),
            ("OtherTexts", &[(1, &[(0x4, 21_000)])]),
        ]);
        let found = Tables::read(&m, BASE)
            .unwrap()
            .search(&m, &BTreeSet::from([21_000, 21_001]));
        let expected = [
            ("MenuTexts", 7, 0x10, 21_000),
            ("MenuTexts", 8, 0x1FC, 21_001),
            ("OtherTexts", 1, 4, 21_000),
        ];
        assert_eq!(found, expected.map(|(t, r, o, n)| (t.to_string(), r, o, n)));
    }

    #[test]
    fn empty_repository_is_none() {
        assert!(Tables::read(&FakeMemory::new(0x100), BASE).is_none());
    }
}
