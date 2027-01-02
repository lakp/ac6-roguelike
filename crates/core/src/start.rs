//! The start of a new game: the JAILBREAK frame, and one random weapon on the first visit to the
//! garage. The same parts are what the player goes back to when they are reset.

use crate::catalogue;
use crate::inventory::{self, INVENTORY, Inventory, PLAYER_GAME_DATA, Unreadable};
use crate::item::{Category, ItemId};
use crate::memory::{Memory, u32_at};
use crate::mission::FIRST_MISSION;
use crate::params::{Change, Tables};
use crate::slot::Slot;
use crate::tuning::Tuning;
use std::collections::BTreeSet;

/// Something on an AC, and where `CharaInitParam` has it.
pub struct Equipment {
    pub name: &'static str,
    pub column: u64,
    /// The kind of part, as in `ItemLotParam`.
    pub kind: u8,
    /// The part that a new game starts with. Apart from the frame, it is what the unmodded game gives.
    start: Option<u32>,
}

/// All of it that is a part.
#[rustfmt::skip]
pub const LOADOUT: [Equipment; 11] = [
    Equipment { name: "right arm", column: 0x14, kind: 0, start: Some(10_010_100) }, // RF-024 TURNER
    Equipment { name: "left arm", column: 0x1C, kind: 0, start: Some(20_010_000) }, // HI-32: BU-TT/A
    Equipment { name: "right back", column: 0x38, kind: 0, start: Some(30_020_100) }, // BML-G1/P20MLT-04
    Equipment { name: "left back", column: 0x34, kind: 0, start: None },
    Equipment { name: "head", column: 0x24, kind: 1, start: Some(50_900_000) }, // JAILBREAK
    Equipment { name: "core", column: 0x28, kind: 1, start: Some(51_900_000) },
    Equipment { name: "arms", column: 0x2C, kind: 1, start: Some(52_900_000) },
    Equipment { name: "legs", column: 0x30, kind: 1, start: Some(53_900_000) },
    Equipment { name: "booster", column: 0x114, kind: 6, start: Some(60_070_400) }, // BST-G1/P10
    Equipment { name: "fcs", column: 0x158, kind: 7, start: Some(70_000_000) }, // FCS-G1/P01
    Equipment { name: "generator", column: 0x154, kind: 5, start: Some(65_000_000) }, // AG-J-098 JOSO
];

/// The parts that a new game starts with.
fn kit() -> impl Iterator<Item = ItemId> {
    LOADOUT.iter().filter_map(|e| Some(ItemId::from_lot(e.kind, e.start?)))
}

/// The kit without its weapons, which the player always has.
pub fn gear() -> impl Iterator<Item = ItemId> {
    kit().filter(|p| p.category() != Category::Weapon)
}

/// Whether the player owns the parts of a new game and nothing else.
pub fn is_kit(inventory: &Inventory) -> bool {
    let known = |i: &&ItemId| catalogue::name(**i).is_some();
    inventory
        .items
        .keys()
        .filter(known)
        .copied()
        .eq(kit().collect::<BTreeSet<_>>())
}

/// Whether the player has the frame that a new game starts with.
pub fn has_frame(inventory: &Inventory) -> bool {
    let mut frame = kit().filter(|p| p.category() == Category::Protector);
    frame.all(|p| inventory.items.contains_key(&p))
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
    wanted.extend(LOADOUT.iter().map(
        |Equipment {
             column, start: part, ..
         }| {
            let part = part.map_or(NONE, |p| p as i32);
            (start + column, part, format!("CharaInitParam {row} +{column:#x}"))
        },
    ));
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
}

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

        let missing = |what: &str| Unreadable(format!("{what} cannot be read"));
        let player = mem.ptr(game_data_man + PLAYER_GAME_DATA).ok_or(missing("the player"))?;
        let equipment = player + EQUIPMENT;
        let slots = mem.bytes(equipment + SLOTS, 4 * SLOT_COUNT).ok_or(missing("the AC"))?;
        let slots: Vec<_> = (0..SLOT_COUNT).filter_map(|i| u32_at(&slots, 4 * i)).collect();
        let entries = inventory::entries(mem, player)?;

        for slot in Slot::NEVER_EMPTY {
            let number = slot.number();
            let part = entries
                .iter()
                .find(|e| slots.get(number as usize) == Some(&e.index))
                .map(|e| e.item);
            if part.and_then(Slot::of) != Some(slot) {
                let part = part.map_or("nothing".into(), |p| p.to_string());
                return Err(Unreadable(format!("slot {number:#x} of the AC holds {part}")));
            }
        }
        // Hidden weapons and things that are no parts have no name.
        let tuning = Tuning::read(mem, game_data_man);
        let wanted = |p| catalogue::name(p).is_some() || tuning.is_some_and(|t| t.lacks(p));
        let parts = entries.into_iter().filter(|e| wanted(e.item)).map(|e| Part {
            item: e.item,
            index: e.index,
            entry: e.address,
            slots: (0..).zip(&slots).filter(|s| *s.1 == e.index).map(|s| s.0).collect(),
        });
        Ok(Self {
            equipment,
            inventory: player + INVENTORY,
            parts: parts.collect(),
        })
    }

    fn find(&self, item: ItemId) -> Option<&Part> {
        self.parts.iter().find(|p| p.item == item)
    }

    /// Those of the wanted parts that the player does not have.
    pub fn missing(&self, wanted: &[ItemId]) -> impl Iterator<Item = ItemId> {
        wanted.iter().copied().filter(|w| self.find(*w).is_none())
    }

    /// Those of the wanted parts that the player has but that are not on the AC, with the slot for each.
    pub fn to_equip(&self, wanted: &[ItemId]) -> impl Iterator<Item = (&Part, u32)> {
        let off = wanted
            .iter()
            .filter_map(|w| self.find(*w))
            .filter(|p| p.slots.is_empty());
        off.filter_map(|p| Some((p, Slot::of(p.item)?.number())))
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::fake::{PLAYER, with_entries};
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
        Inventory { items }
    }

    #[test]
    fn knows_the_kit() {
        assert!(kit().all(|p| catalogue::name(p).is_some()));
        // Hidden weapons and repair kits do not matter.
        let hidden = [ItemId(299_100), ItemId(0x4000_0019)];
        assert!(is_kit(&inventory(kit().chain(hidden))));
        let more = inventory(kit().chain([ItemId(10_000_100)]));
        assert!(!is_kit(&more) && has_frame(&more));
        let less = inventory(kit().skip(1));
        assert!(!is_kit(&less) && has_frame(&less));
        assert!(!has_frame(&inventory([])));
    }

    /// Slots of the AC and entries of the inventory, which start at 64.
    fn with_ac(slots: &[(usize, i32)], entries: &[u32]) -> FakeMemory {
        let entries: Vec<_> = entries.iter().map(|item| (u32::from(*item != 0), *item, 1)).collect();
        let mut m = with_entries(&entries);
        for slot in 0..0x34 {
            m.put_i32(PLAYER + 0x24C + 4 * slot, -1);
        }
        for (slot, index) in slots {
            m.put_i32(PLAYER + 0x24C + 4 * slot, *index);
        }
        m
    }

    /// The kit without its weapons: its slots from this place on, and its entries.
    fn gear_on_ac(first: i32) -> ([(usize, i32); 7], Vec<u32>) {
        let mut places = first..;
        let slots = [0x12, 0x13, 0x14, 0x15, 0x17, 0x19, 0x18].map(|slot| (slot, places.next().unwrap()));
        (slots, gear().map(|p| p.0).collect())
    }

    #[test]
    fn finds_parts_and_their_slots() {
        let (gear_slots, gear_entries) = gear_on_ac(68);
        let entries = [&[299_100, 10_010_100, 0, 20_010_000], &gear_entries[..]].concat();
        let slots = [&[(0, 67), (1, 65), (4, 64)], &gear_slots[..]].concat();
        let found = Parts::read(&with_ac(&slots, &entries), BASE).unwrap();
        assert_eq!((found.equipment, found.inventory), (BASE + 0x330, BASE + 0x700));
        let part = |item, index: u32, slots: &[u32]| Part {
            item: ItemId(item),
            index,
            entry: BASE + 0x1000 + 0x10 * u64::from(index - 64),
            slots: slots.to_vec(),
        };
        let weapons = [part(10_010_100, 65, &[1]), part(20_010_000, 67, &[0])];
        assert_eq!(found.parts[..2], weapons);
        assert_eq!(found.parts.len(), 9, "the hidden one is left out");
        assert!(found.to_take_off().eq(&weapons));
        assert!(found.to_remove().eq(weapons.iter().rev()), "the kit stays");
        let kit: Vec<_> = gear().collect();
        assert!(found.to_equip(&kit).next().is_none() && found.missing(&kit).next().is_none());
        assert!(Parts::read(&FakeMemory::new(0x20), BASE).is_err());
    }

    #[test]
    fn rejects_an_ac_that_is_not_where_it_must_be() {
        let (slots, mut entries) = gear_on_ac(64);
        entries.push(10_010_100);
        let error = |slots: &[_]| Parts::read(&with_ac(slots, &entries), BASE).unwrap_err().to_string();
        assert_eq!(error(&slots[..3]), "slot 0x15 of the AC holds nothing");
        assert_eq!(error(&slots[..6]), "slot 0x18 of the AC holds nothing");
        assert!(error(&[(0x12, 71)]).contains("TURNER"));
        let swapped = [&slots[..5], &[(0x19, 70), (0x18, 69)]].concat();
        assert!(error(&swapped).contains("slot 0x18 of the AC holds Fcs"));
    }

    #[test]
    fn expansions_go_with_their_tuning() {
        let (gear_slots, mut entries) = gear_on_ac(64);
        entries.extend([75_000_000, 75_010_000]);
        let slots = [&gear_slots[..], &[(0x1A, 71)]].concat();
        let mut m = with_ac(&slots, &entries);
        let count = |m: &FakeMemory| Parts::read(m, BASE).unwrap().parts.len();
        assert_eq!(count(&m), 7, "the levels are not there");
        m.put_ptr(0x100 + 0x1368, 0x1800);
        m.put_i32(0x1800 + 0x34, 1);
        let parts = Parts::read(&m, BASE).unwrap();
        assert!(parts.to_remove().eq(parts.to_take_off()), "Pulse Armor stays");
        let off: Vec<_> = parts.to_take_off().map(|p| (p.item.0, p.slots.clone())).collect();
        assert_eq!(off, [(75_000_000, vec![0x1A])]);
        m.put_i32(0x1800 + 0x30, 1);
        assert_eq!(count(&m), 7);
    }

    #[test]
    fn knows_where_parts_go() {
        let others = [
            (1, 50_010_000),
            (1, 51_010_000),
            (1, 52_010_000),
            (1, 53_010_000),
            (6, 60_010_000),
            (7, 70_010_300),
            (5, 65_010_200),
        ];
        let others = others.map(|(category, row)| ItemId::from_lot(category, row).0);
        let (mut slots, kit) = gear_on_ac(64);
        let weapons = [10_010_100, 20_010_000, 30_270_000, 35_270_000];
        let entries = [&others[..], &kit, &weapons].concat();
        let wanted = [&kit[..], &weapons].concat();
        let wanted: Vec<_> = wanted.into_iter().map(ItemId).collect();
        let expected = [0x12, 0x13, 0x14, 0x15, 0x17, 0x19, 0x18, 1, 0, 3, 2];
        let places = |slots: &[_]| {
            let parts = Parts::read(&with_ac(slots, &entries), BASE).unwrap();
            let places = parts.to_equip(&wanted).map(|(part, slot)| (part.item, slot));
            places.collect::<Vec<_>>()
        };
        assert!(places(&slots).into_iter().eq(wanted.iter().copied().zip(expected)));
        // A tank has no booster.
        slots[4].1 = -1;
        assert_eq!(places(&slots)[4], (wanted[4], 0x17));

        let parts = Parts::read(&with_ac(&slots, &entries[..8]), BASE).unwrap();
        assert!(parts.missing(&wanted).eq(wanted[1..].iter().copied()));
        assert_eq!(parts.to_equip(&wanted).count(), 1, "only what the player has");
        assert!(parts.to_remove().map(|p| p.index).eq((64..=70).rev()));
    }
}
