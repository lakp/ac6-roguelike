//! The start of a new game: the JAILBREAK frame, and one random weapon on the first visit to the
//! garage. The same parts are what the player goes back to when they are reset.

use crate::catalogue;
use crate::inventory::{self, INVENTORY, Inventory, PLAYER_GAME_DATA, Unreadable};
use crate::item::{Category, ItemId};
use crate::memory::{Memory, u32_at};
use crate::mission::FIRST_MISSION;
use crate::params::{Change, Tables};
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
    /// For each slot of the AC, the place in the inventory of what is in it, or -1.
    slots: Vec<u32>,
}

/// Head, core, arms and legs: the slot for each, and what the rows of its parts start with. An AC
/// always has them.
const FRAME: [(u32, u32); 4] = [(0x12, 50), (0x13, 51), (0x14, 52), (0x15, 53)];

/// The same for weapons: left arm, right arm, left back and right back. Melee weapons and shields only go on the left arm.
const WEAPONS: [(u32, u32); 6] = [(0, 15), (0, 20), (0, 25), (1, 10), (2, 35), (3, 30)];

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

        for (slot, kind) in FRAME {
            let part = entries
                .iter()
                .find(|e| slots.get(slot as usize) == Some(&e.index))
                .map(|e| e.item);
            let fits = |p: &ItemId| p.category() == Category::Protector && p.row() / 1_000_000 == kind;
            if !part.as_ref().is_some_and(fits) {
                let part = part.map_or("nothing".into(), |p| p.to_string());
                return Err(Unreadable(format!("slot {slot:#x} of the AC holds {part}")));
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
        let owned = gear().filter_map(|g| self.find(g));
        owned.filter(|(p, _)| p.slots.is_empty()).collect()
    }

    /// This part, with the slot for it. `None` if the player does not have it.
    pub fn find(&self, item: ItemId) -> Option<(&Part, Result<u32, Unreadable>)> {
        let part = self.parts.iter().find(|p| p.item == item)?;
        Some((part, self.slot_for(item)))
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

    /// Where on the AC a part goes. For internals, that is where there is one now.
    /// Only tanks have no booster. The game numbers booster, generator and FCS one after another.
    fn slot_for(&self, item: ItemId) -> Result<u32, Unreadable> {
        let holding = |kind: Category| {
            let on_ac = self.parts.iter().filter(|p| p.item.category() == kind);
            let slots: Vec<_> = on_ac.flat_map(|p| p.slots.iter().copied()).collect();
            <[u32; 1]>::try_from(slots).ok().map(|[slot]| slot)
        };
        let fixed = |slots: &[(u32, u32)]| slots.iter().find(|s| s.1 == item.row() / 1_000_000).map(|s| s.0);
        let slot = match item.category() {
            Category::Weapon => fixed(&WEAPONS),
            Category::Protector => fixed(&FRAME),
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

    #[test]
    fn every_weapon_has_a_slot() {
        let frame = [50, 51, 52, 53].map(|n| ItemId::from_lot(1, n * 1_000_000 + 900_000).0);
        let on_ac = [(0x12, 64), (0x13, 65), (0x14, 66), (0x15, 67)];
        let parts = Parts::read(&with_ac(&on_ac, &frame), BASE).unwrap();
        const LEFT: [u32; 2] = [0, 2];
        for (item, name) in catalogue::all().iter().filter(|p| p.0.category() == Category::Weapon) {
            let slot = parts.slot_for(*item).unwrap();
            if name.ends_with("(L)") {
                assert!(LEFT.contains(&slot), "{name}: {slot}");
            } else if name.ends_with("(R)") {
                assert!(!LEFT.contains(&slot), "{name}: {slot}");
            }
        }
        // RF-024 TURNER, HI-32: BU-TT/A, and VE-60SNA on both sides of the back.
        let slots = [10_010_100, 20_010_000, 30_270_000, 35_270_000].map(|w| parts.slot_for(ItemId(w)).unwrap());
        assert_eq!(slots, [1, 0, 3, 2]);
        assert!(parts.slot_for(ItemId(75_000_000)).is_err(), "a core expansion");
        assert!(parts.find(ItemId(10_010_100)).is_none(), "not owned");
    }
}
