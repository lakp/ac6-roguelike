//! The start of a new game: the JAILBREAK frame, and one random weapon on the first visit to the
//! garage. The same parts are what the player goes back to when they are reset.

use crate::catalogue;
use crate::flags::Snapshot;
use crate::inventory::{Inventory, PLAYER_GAME_DATA};
use crate::item::{Category, ItemId};
use crate::memory::{Memory, u32_at};
use crate::params::{Change, Tables};
use crate::tuning::Tuning;
use std::collections::BTreeSet;
use std::fmt;

/// The columns of `CharaInitParam` for equipment, the kind of part in each, and the part that a new
/// game starts with. Apart from the frame, it is what the unmodded game gives.
const KIT: [(u64, u8, Option<u32>); 11] = [
    (0x14, 0, Some(10_010_100)), // right arm: RF-024 TURNER
    (0x1C, 0, Some(20_010_000)), // left arm: HI-32: BU-TT/A
    (0x38, 0, Some(30_020_100)), // right back: BML-G1/P20MLT-04
    (0x34, 0, None),             // left back
    (0x24, 1, Some(50_900_000)), // JAILBREAK
    (0x28, 1, Some(51_900_000)),
    (0x2C, 1, Some(52_900_000)),
    (0x30, 1, Some(53_900_000)),
    (0x114, 6, Some(60_070_400)), // BST-G1/P10
    (0x158, 7, Some(70_000_000)), // FCS-G1/P01
    (0x154, 5, Some(65_000_000)), // AG-J-098 JOSO
];

/// `MissionParam` row of the first mission, Illegal Entry.
pub const FIRST_MISSION: i32 = 2010;

fn kit() -> BTreeSet<ItemId> {
    let parts = KIT
        .iter()
        .filter_map(|(_, kind, part)| Some(ItemId::from_lot(*kind, (*part)?)));
    parts.collect()
}

/// The kit without its weapons, which the player always has.
pub fn gear() -> impl Iterator<Item = ItemId> {
    let parts = KIT
        .iter()
        .filter_map(|(_, kind, part)| Some(ItemId::from_lot(*kind, (*part)?)));
    parts.filter(|p| p.category() != Category::Weapon)
}

/// Whether the player owns the parts of a new game and nothing else.
pub fn is_kit(inventory: &Inventory) -> bool {
    let known = |i: &&ItemId| catalogue::name(**i).is_some();
    inventory.items.keys().filter(known).copied().collect::<BTreeSet<_>>() == kit()
}

/// Whether the player has the frame that a new game starts with.
pub fn has_frame(inventory: &Inventory) -> bool {
    let kit = kit();
    let mut frame = kit.iter().filter(|p| p.category() == Category::Protector);
    frame.all(|p| inventory.items.contains_key(p))
}

/// What to change so that a new game starts with the kit. `row` is the row of `CharaInitParam` that
/// the game takes the start from. Changes made before are left out.
///
/// A row can refer to a stored AC design, which then counts instead of the row's own parts. The
/// first mission also lends the player an AC, from the same row.
pub fn changes(mem: &impl Memory, tables: &Tables, row: u32) -> Result<Vec<Change>, String> {
    const DESIGN: u64 = 0xA8;
    const LENT_AC: u64 = 0x11C;
    const NONE: i32 = -1;
    let find = |table: &str, id: u32| {
        let rows = tables.rows(mem, table).ok_or(format!("{table} is missing"))?;
        let row = rows
            .iter()
            .find(|r| r.0 == id)
            .ok_or(format!("{table} has no row {id}"))?;
        Ok::<_, String>(row.1)
    };
    let (start, mission) = (
        find("CharaInitParam", row)?,
        find("MissionParam", FIRST_MISSION as u32)?,
    );
    let mut wanted = vec![
        (start + DESIGN, NONE, format!("CharaInitParam {row} +{DESIGN:#x}")),
        // 0 is what other missions have.
        (
            mission + LENT_AC,
            0,
            format!("MissionParam {FIRST_MISSION} +{LENT_AC:#x}"),
        ),
    ];
    wanted.extend(KIT.iter().map(|(column, _, part)| {
        let part = part.map_or(NONE, |p| p as i32);
        (start + column, part, format!("CharaInitParam {row} +{column:#x}"))
    }));
    let mut changes = Vec::new();
    for (address, new, place) in wanted {
        let old = mem.i32(address).ok_or(format!("{place} cannot be read"))?;
        if old != new {
            changes.push(Change {
                address,
                old,
                new,
                place,
            });
        }
    }
    Ok(changes)
}

/// Whether the first visit to the garage in a playthrough has begun between two moments of the same
/// game. The flag for having cleared the first mission comes on then.
pub fn first_visit(old: &Snapshot, now: &Snapshot) -> bool {
    old.is_set(crate::loghunt::MISSION_MENU) && !old.is_set(CLEARED) && now.is_set(CLEARED)
}

/// Whether the first mission has been won before.
pub fn is_cleared(flags: &Snapshot) -> bool {
    flags.is_set(CLEARED)
}

const CLEARED: u32 = 3400;

/// Which playthrough this is, from 0.
pub fn playthrough(mem: &impl Memory, game_data_man: u64) -> Option<i32> {
    mem.i32(game_data_man + 0x170)
}

/// A part in the inventory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub item: ItemId,
    /// Its place in the inventory.
    pub index: u32,
    /// Address of its entry there.
    pub entry: u64,
    /// Where on the AC it is, if it is.
    pub slots: Vec<u32>,
}

/// The parts the player has, and what the game's functions need to work on them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parts {
    /// Address of the equipment, `EquipGameData`.
    pub equipment: u64,
    /// Address of the inventory, `EquipInventoryData`.
    pub inventory: u64,
    pub parts: Vec<Part>,
    /// For each slot of the AC, the place in the inventory of what is in it, or -1.
    slots: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreadable(String);

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Head, core, arms and legs: the slot for each, and what the rows of its parts start with. An AC
/// always has them.
const FRAME: [(u32, u32); 4] = [(0x12, 50), (0x13, 51), (0x14, 52), (0x15, 53)];

fn is_gear(part: &Part) -> bool {
    gear().any(|p| p == part.item)
}

impl Parts {
    /// Includes core expansions that the player no longer has the OS Tuning for.
    ///
    /// Fails if the slots of the AC do not hold what they must, because then they would be read in
    /// the wrong way.
    pub fn read(mem: &impl Memory, game_data_man: u64) -> Result<Self, Unreadable> {
        const EQUIPMENT: u64 = 0x230;
        const SLOTS: u64 = 0x1C;
        const SLOT_COUNT: usize = 0x34;
        const INVENTORY: u64 = 0x3D0;
        /// Places before this number are for other things, in another list.
        const FIRST: u64 = 0x1C;
        const LIST: u64 = 0x30;
        const LAST: u64 = 0x70;
        const ENTRY: usize = 0x10;
        const MOST: u32 = 20_000;

        let missing = |what: &str| Unreadable(format!("{what} cannot be read"));
        let player = mem.ptr(game_data_man + PLAYER_GAME_DATA).ok_or(missing("the player"))?;
        let equipment = player + EQUIPMENT;
        let inventory = equipment + INVENTORY;
        let number = |at| mem.i32(at).and_then(|n| u32::try_from(n).ok());
        let slots = mem.bytes(equipment + SLOTS, 4 * SLOT_COUNT).ok_or(missing("the AC"))?;
        let slots: Vec<_> = (0..SLOT_COUNT).filter_map(|i| u32_at(&slots, 4 * i)).collect();
        let range = number(inventory + FIRST).zip(number(inventory + LAST));
        let (first, last) = range.ok_or(missing("the size of the inventory"))?;
        let count = (last + 1).saturating_sub(first);
        if count > MOST {
            return Err(Unreadable(format!("the inventory has {count} entries")));
        }
        let list = mem.ptr(inventory + LIST).ok_or(missing("the inventory"))?;
        let raw = mem
            .bytes(list, count as usize * ENTRY)
            .ok_or(missing("the inventory"))?;
        let entries: Vec<_> = (first..)
            .zip(raw.as_chunks::<ENTRY>().0)
            .filter_map(|(index, e)| {
                let (handle, item) = (u32_at(e, 0)?, u32_at(e, 4)?);
                (handle != 0 && handle != u32::MAX && u32_at(e, 8)? != 0).then_some((index, ItemId(item)))
            })
            .collect();

        for (slot, kind) in FRAME {
            let part = entries
                .iter()
                .find(|e| slots.get(slot as usize) == Some(&e.0))
                .map(|e| e.1);
            let fits = |p: &ItemId| p.category() == Category::Protector && p.row() / 1_000_000 == kind;
            if !part.as_ref().is_some_and(fits) {
                let part = part.map_or("nothing".into(), |p| p.to_string());
                return Err(Unreadable(format!("slot {slot:#x} of the AC holds {part}")));
            }
        }
        // Hidden weapons and things that are no parts have no name.
        let tuning = Tuning::read(mem, game_data_man);
        let wanted = |p| catalogue::name(p).is_some() || tuning.is_some_and(|t| t.lacks(p));
        let parts = entries.into_iter().filter(|e| wanted(e.1)).map(|(index, item)| Part {
            item,
            index,
            entry: list + u64::from(index - first) * ENTRY as u64,
            slots: (0..).zip(&slots).filter(|s| *s.1 == index).map(|s| s.0).collect(),
        });
        Ok(Self {
            equipment,
            inventory,
            parts: parts.collect(),
            slots,
        })
    }

    /// The parts of the kit, apart from its weapons, that the player does not have.
    pub fn missing(&self) -> Vec<ItemId> {
        let has = |item| self.parts.iter().any(|p| p.item == item);
        gear().filter(|p| !has(*p)).collect()
    }

    /// The parts of the kit, apart from its weapons, that are not on the AC, with the slot for each.
    pub fn to_equip(&self) -> Vec<(&Part, Result<u32, Unreadable>)> {
        let off = gear().filter_map(|g| self.parts.iter().find(|p| p.item == g));
        let off = off.filter(|p| p.slots.is_empty());
        off.map(|p| (p, self.slot_for(p.item))).collect()
    }

    /// The weapons on the AC.
    pub fn to_take_off(&self) -> impl Iterator<Item = &Part> {
        let weapons = self.parts.iter().filter(|p| p.item.category() == Category::Weapon);
        weapons.filter(|p| !p.slots.is_empty())
    }

    /// Everything but the kit without its weapons. The last one comes first, because removing it does
    /// not move the others.
    pub fn to_remove(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().rev().filter(|p| !is_gear(p))
    }

    /// Where on the AC a frame part or internal goes. For internals, that is where there is one now.
    /// Only tanks have no booster. The game numbers booster, generator and FCS one after another.
    fn slot_for(&self, item: ItemId) -> Result<u32, Unreadable> {
        let holding = |kind: Category| {
            let on_ac = self.parts.iter().filter(|p| p.item.category() == kind);
            let slots: Vec<_> = on_ac.flat_map(|p| p.slots.iter().copied()).collect();
            <[u32; 1]>::try_from(slots).ok().map(|[slot]| slot)
        };
        let slot = match item.category() {
            Category::Protector => FRAME.iter().find(|f| f.1 == item.row() / 1_000_000).map(|f| f.0),
            Category::Booster => holding(Category::Booster).or_else(|| {
                let (generator, fcs) = (holding(Category::Generator)?, holding(Category::Fcs)?);
                let slot = generator.checked_sub(1).filter(|_| fcs == generator + 1)?;
                (self.slots.get(slot as usize) == Some(&u32::MAX)).then_some(slot)
            }),
            kind @ (Category::Generator | Category::Fcs) => holding(kind),
            _ => None,
        };
        slot.ok_or_else(|| Unreadable(format!("the slot for {item} is not known")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::{BASE, FakeMemory};
    use crate::params::fake::with_tables;
    use std::collections::BTreeMap;

    #[test]
    fn changes_the_start_and_the_first_mission_only() {
        let mut m = with_tables(&[
            (
                "CharaInitParam",
                &[(800, &[(0xA8, 800), (0x24, -1)]), (30_000_000, &[(0xA8, 30_000_000)])],
            ),
            (
                "MissionParam",
                &[(2010, &[(0x11C, 30_000_020)]), (4200, &[(0x11C, 30_000_000)])],
            ),
        ]);
        let tables = Tables::read(&m, BASE).unwrap();
        let before = m.0.clone();
        let all = changes(&m, &tables, 800).unwrap();
        for c in &all {
            assert_eq!(m.i32(c.address), Some(c.old));
            m.put_i32((c.address - BASE) as usize, c.new);
        }
        assert_eq!(changes(&m, &tables, 800), Ok(vec![]), "nothing left to do");
        let row = |table: &str, id| {
            let rows = tables.rows(&m, table).unwrap();
            rows.iter().find(|r| r.0 == id).unwrap().1
        };
        let start = row("CharaInitParam", 800);
        let columns = [0xA8, 0x14, 0x34, 0x24, 0x30, 0x154].map(|c| m.i32(start + c).unwrap());
        assert_eq!(columns, [-1, 10_010_100, -1, 50_900_000, 53_900_000, 65_000_000]);
        assert_eq!(m.i32(row("MissionParam", 2010) + 0x11C), Some(0));
        for (table, id) in [("CharaInitParam", 30_000_000), ("MissionParam", 4200)] {
            let at = (row(table, id) - BASE) as usize;
            assert_eq!(m.0[at..at + 0x200], before[at..at + 0x200], "{table} {id}");
        }
        assert!(changes(&m, &tables, 5).is_err_and(|e| e.contains("no row 5")));
    }

    fn inventory(items: impl IntoIterator<Item = ItemId>) -> Inventory {
        let items: BTreeMap<_, _> = items.into_iter().map(|i| (i, 1)).collect();
        Inventory {
            count: 0,
            slots: 0,
            items,
        }
    }

    #[test]
    fn knows_the_kit() {
        assert!(kit().iter().all(|p| catalogue::name(*p).is_some()));
        // Hidden weapons and repair kits do not matter.
        let hidden = [ItemId(299_100), ItemId(0x4000_0019)];
        assert!(is_kit(&inventory(kit().into_iter().chain(hidden))));
        let more = inventory(kit().into_iter().chain([ItemId(10_000_100)]));
        assert!(!is_kit(&more) && has_frame(&more));
        let less = inventory(kit().into_iter().skip(1));
        assert!(!is_kit(&less) && has_frame(&less));
        assert!(!has_frame(&inventory([])));
    }

    #[test]
    fn notices_the_first_visit() {
        let first = |old: &[u32], now: &[u32]| first_visit(&Snapshot::of(old), &Snapshot::of(now));
        assert!(first(&[3122], &[3122, 3400]));
        assert!(!first(&[], &[3122, 3400]), "a save was loaded");
        assert!(!first(&[3122, 3400], &[3122, 3400]));
    }

    /// Slots of the AC and entries of the inventory, which start at 64.
    fn with_ac(slots: &[(usize, i32)], entries: &[u32]) -> FakeMemory {
        let mut m = FakeMemory::new(0x2000);
        let (player, list) = (0x100, 0x1000);
        m.put_ptr(0x8, player);
        for slot in 0..0x34 {
            m.put_i32(player + 0x24C + 4 * slot, -1);
        }
        for (slot, index) in slots {
            m.put_i32(player + 0x24C + 4 * slot, *index);
        }
        m.put_i32(player + 0x61C, 64);
        m.put_ptr(player + 0x630, list);
        m.put_i32(player + 0x670, 63 + entries.len() as i32);
        for (i, item) in entries.iter().enumerate() {
            m.put_i32(list + 0x10 * i, i32::from(*item != 0));
            m.put_i32(list + 0x10 * i + 4, *item as i32);
            m.put_i32(list + 0x10 * i + 8, 1);
        }
        m
    }

    #[test]
    fn finds_parts_and_their_slots() {
        let frame = [50, 51, 52, 53].map(|n| ItemId::from_lot(1, n * 1_000_000 + 900_000).0);
        let mut entries = vec![299_100, 10_010_100, 0, 20_010_000];
        entries.extend(frame);
        let slots = [
            (0, 67),
            (1, 65),
            (4, 64),
            (0x12, 68),
            (0x13, 69),
            (0x14, 70),
            (0x15, 71),
        ];
        let m = with_ac(&slots, &entries);
        let found = Parts::read(&m, BASE).unwrap();
        assert_eq!((found.equipment, found.inventory), (BASE + 0x330, BASE + 0x700));
        let part = |item, index: u32, slots: &[u32]| Part {
            item: ItemId(item),
            index,
            entry: BASE + 0x1000 + 0x10 * u64::from(index - 64),
            slots: slots.to_vec(),
        };
        let weapons = [part(10_010_100, 65, &[1]), part(20_010_000, 67, &[0])];
        assert_eq!(found.parts[..2], weapons);
        assert_eq!(found.parts.len(), 6, "the hidden one is left out");
        assert!(found.to_take_off().eq(&weapons));
        assert!(found.to_remove().eq(weapons.iter().rev()), "JAILBREAK stays");
        assert!(found.to_equip().is_empty());

        let wrong = Parts::read(&with_ac(&slots[..6], &entries), BASE).unwrap_err();
        assert_eq!(wrong.to_string(), "slot 0x15 of the AC holds nothing");
        let wrong = Parts::read(&with_ac(&[(0x12, 65)], &entries), BASE).unwrap_err();
        assert!(wrong.to_string().contains("TURNER"));
        assert!(Parts::read(&FakeMemory::new(0x20), BASE).is_err());
    }

    #[test]
    fn expansions_go_with_their_tuning() {
        let mut entries = [50, 51, 52, 53]
            .map(|n| ItemId::from_lot(1, n * 1_000_000 + 900_000).0)
            .to_vec();
        entries.extend([75_000_000, 75_010_000]);
        let slots = [(0x12, 64), (0x13, 65), (0x14, 66), (0x15, 67), (0x1A, 68)];
        let mut m = with_ac(&slots, &entries);
        let count = |m: &FakeMemory| Parts::read(m, BASE).unwrap().parts.len();
        assert_eq!(count(&m), 4, "the levels are not there");
        m.put_ptr(0x100 + 0x1368, 0x1800);
        m.put_i32(0x1800 + 0x34, 1);
        let parts = Parts::read(&m, BASE).unwrap();
        assert!(parts.to_remove().eq(parts.to_take_off()), "Pulse Armor stays");
        let off: Vec<_> = parts.to_take_off().map(|p| (p.item.0, p.slots.clone())).collect();
        assert_eq!(off, [(75_000_000, vec![0x1A])]);
        m.put_i32(0x1800 + 0x30, 1);
        assert_eq!(count(&m), 4);
    }

    #[test]
    fn knows_where_the_kit_goes() {
        let other = [50_010_000, 51_010_000, 52_010_000, 53_010_000].map(|p| ItemId::from_lot(1, p).0);
        let others = other
            .into_iter()
            .chain([(6, 60_010_000), (5, 65_010_200), (7, 70_010_300)].map(|p| {
                let item = ItemId::from_lot(p.0, p.1);
                item.0
            }));
        let entries: Vec<_> = others.chain(gear().map(|p| p.0)).collect();
        let on_ac = |slots: &[usize]| {
            let slots: Vec<_> = slots.iter().copied().zip(64..).collect();
            Parts::read(&with_ac(&slots, &entries), BASE).unwrap()
        };
        let slots = |parts: &Parts| {
            let slots = parts
                .to_equip()
                .into_iter()
                .map(|(p, slot)| (p.item.category(), slot.ok()));
            slots.collect::<Vec<_>>()
        };
        let parts = on_ac(&[0x12, 0x13, 0x14, 0x15, 0x17, 0x18, 0x19]);
        let frame = [0x12, 0x13, 0x14, 0x15].map(|s| (Category::Protector, Some(s)));
        let internals = [
            (Category::Booster, Some(0x17)),
            (Category::Fcs, Some(0x19)),
            (Category::Generator, Some(0x18)),
        ];
        assert_eq!(slots(&parts), [&frame[..], &internals].concat());
        assert!(parts.missing().is_empty() && parts.to_take_off().next().is_none());
        let removed: Vec<_> = parts.to_remove().map(|p| p.index).collect();
        assert_eq!(removed, [70, 69, 68, 67, 66, 65, 64]);

        // A tank: its booster is in the inventory only.
        let mut m = with_ac(
            &[(0x12, 64), (0x13, 65), (0x14, 66), (0x15, 67), (0x18, 69), (0x19, 70)],
            &entries,
        );
        assert_eq!(slots(&Parts::read(&m, BASE).unwrap())[4..], internals);
        m.put_i32(0x100 + 0x24C + 4 * 0x17, 40);
        assert_eq!(slots(&Parts::read(&m, BASE).unwrap())[4], (Category::Booster, None));

        let few = with_ac(&[(0x12, 64), (0x13, 65), (0x14, 66), (0x15, 67)], &entries[..8]);
        let few = Parts::read(&few, BASE).unwrap();
        assert_eq!(few.missing(), gear().skip(1).collect::<Vec<_>>());
    }
}
