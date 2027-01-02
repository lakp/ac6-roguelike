//! Which parts the random system hands out.

use crate::catalogue;
use crate::item::{Category, ItemId};
use crate::start;
use std::collections::{BTreeMap, BTreeSet};

/// VE-60SNA, right and left.
const NEEDLES: [ItemId; 2] = [ItemId::from_lot(0, 30_270_000), ItemId::from_lot(0, 35_270_000)];

/// Whether the game may give this at a fixed point in the story. Parts come from the random system
/// instead; other items are not its business.
pub fn may_be_fixed(item: ItemId) -> bool {
    !matches!(
        item.category(),
        Category::Weapon | Category::Protector | Category::Generator | Category::Booster | Category::Fcs
    )
}

/// Whether a chest or Loghunt gives random parts instead of this item.
pub fn is_replaced(item: ItemId) -> bool {
    !may_be_fixed(item) && catalogue::name(item).is_some()
}

/// How the draw favors the slots that the player owns the fewest parts for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Balance {
    /// How often a part goes to one of these slots.
    pub percent: u32,
    /// The frame and internal parts that the player starts with do not count.
    pub ignore_starting_parts: bool,
}

impl Default for Balance {
    fn default() -> Self {
        Self {
            percent: 50,
            ignore_starting_parts: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Slot {
    RightArm,
    LeftArm,
    RightBack,
    LeftBack,
    Head,
    Core,
    Arms,
    Legs,
    Generator,
    Booster,
    Fcs,
}

fn slot(part: ItemId) -> Option<Slot> {
    Some(match (part.category(), part.row() / 1_000_000) {
        (Category::Weapon, 10) => Slot::RightArm,
        // Melee weapons and shields only go on the left.
        (Category::Weapon, 15 | 20 | 25) => Slot::LeftArm,
        (Category::Weapon, 30) => Slot::RightBack,
        (Category::Weapon, 35) => Slot::LeftBack,
        (Category::Protector, 50) => Slot::Head,
        (Category::Protector, 51) => Slot::Core,
        (Category::Protector, 52) => Slot::Arms,
        (Category::Protector, 53) => Slot::Legs,
        (Category::Generator, _) => Slot::Generator,
        (Category::Booster, _) => Slot::Booster,
        (Category::Fcs, _) => Slot::Fcs,
        _ => return None,
    })
}

/// A part the player does not own, picked with random numbers. `None` if they own every part.
pub fn draw(owned: impl Fn(ItemId) -> bool, balance: &Balance, mut random: impl FnMut() -> u64) -> Option<ItemId> {
    let starting: Vec<_> = start::gear().filter(|_| balance.ignore_starting_parts).collect();
    let mut left = Vec::new();
    let mut counts = BTreeMap::new();
    for (part, _) in catalogue::all() {
        let Some(slot) = slot(*part) else { continue };
        let count = counts.entry(slot).or_insert(0);
        if !owned(*part) {
            left.push((slot, *part));
        } else if !starting.contains(part) {
            *count += 1;
        }
    }
    if random() % 100 < u64::from(balance.percent) {
        let fewest = left.iter().map(|(slot, _)| counts[slot]).min()?;
        let slots: BTreeSet<_> = left.iter().map(|l| l.0).filter(|s| counts[s] == fewest).collect();
        let chosen = pick(&Vec::from_iter(slots), random())?;
        left.retain(|(slot, _)| *slot == chosen);
    }
    pick(&left, random()).map(|(_, part)| part)
}

/// Whether the next mission is the one that needs VE-60SNA, Destroy the Ice Worm. `is_on` tells whether an event flag is
/// on. The garage turns the first one on in every playthrough.
pub fn needle_due(is_on: impl Fn(u32) -> bool) -> bool {
    const MISSION_IS_NEXT: u32 = 3466;
    const MISSION_IS_CLEARED: u32 = 3430;
    is_on(MISSION_IS_NEXT) && !is_on(MISSION_IS_CLEARED)
}

/// One of the two VE-60SNA, if the player has neither.
pub fn draw_needle(owned: impl Fn(ItemId) -> bool, random: u64) -> Option<ItemId> {
    pick(&NEEDLES, random).filter(|_| !NEEDLES.into_iter().any(owned))
}

/// The weapon for a new game: any but the shields and those that the start kit cannot power.
pub fn draw_start(owned: impl Fn(ItemId) -> bool, random: u64) -> Option<ItemId> {
    const SHIELDS: u32 = 25;
    const TOO_HUNGRY: [u32; 2] = [30_220_000, 35_220_000]; // VE-60LCA
    let may_start = |part: &ItemId| {
        part.category() == Category::Weapon
            && part.row() / 1_000_000 != SHIELDS
            && !TOO_HUNGRY.contains(&part.row())
            && !owned(*part)
    };
    let weapons: Vec<_> = catalogue::all().iter().map(|p| p.0).filter(may_start).collect();
    pick(&weapons, random)
}

fn pick<T: Copy>(from: &[T], random: u64) -> Option<T> {
    from.get(random.checked_rem(from.len() as u64)? as usize).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_part_may_be_fixed() {
        // JAILBREAK, ALBA and C3 heads, VE-60SNA, and a weapon, generator, booster and FCS from the training.
        let parts = [
            (1, 50_900_000),
            (1, 50_080_200),
            (1, 50_000_300),
            (0, 30_270_000),
            (0, 10_020_100),
            (5, 65_010_200),
            (6, 60_020_000),
            (7, 70_010_300),
        ];
        for (category, row) in parts {
            assert!(!may_be_fixed(ItemId::from_lot(category, row)));
        }
        assert!(may_be_fixed(ItemId::from_lot(4, 13_021_500)), "not a part");
    }

    /// Numbers that look random, and are the same in each run (splitmix64).
    fn numbers() -> impl FnMut() -> u64 {
        let mut state = 1u64;
        move || {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let z = (state ^ (state >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
    }

    const fn balance(percent: u32, ignore_starting_parts: bool) -> Balance {
        Balance {
            percent,
            ignore_starting_parts,
        }
    }

    /// Draws up to this many parts after the starting gear, one after another. Returns everything the player owns then,
    /// and the slots of the drawn parts in order.
    fn collect(balance: &Balance, most: usize) -> (BTreeSet<ItemId>, Vec<Slot>) {
        let (mut owned, mut slots, mut random) = (start::gear().collect::<BTreeSet<_>>(), Vec::new(), numbers());
        while slots.len() < most
            && let Some(part) = draw(|p| owned.contains(&p), balance, &mut random)
        {
            assert!(owned.insert(part), "{part} drawn twice");
            slots.push(slot(part).unwrap());
        }
        (owned, slots)
    }

    #[test]
    fn every_part_has_a_slot() {
        assert!(catalogue::all().iter().all(|p| slot(p.0).is_some()));
    }

    #[test]
    fn reaches_every_part() {
        for percent in [0, 50, 100] {
            let (owned, _) = collect(&balance(percent, true), usize::MAX);
            assert_eq!(owned.len(), catalogue::all().len());
            assert!(
                owned.contains(&ItemId::from_lot(1, 50_000_300)),
                "C3 parts are in the pool"
            );
            assert!(NEEDLES.iter().all(|n| owned.contains(n)));
        }
    }

    #[test]
    fn without_balancing_all_parts_are_equally_likely() {
        let mut random = numbers();
        let weapons = (0..4000)
            .filter_map(|_| draw(|_| false, &balance(0, true), &mut random))
            .filter(|p| p.category() == Category::Weapon);
        // 194 of 314 parts.
        let percent = weapons.count() / 40;
        assert!((59..=65).contains(&percent), "{percent}");
    }

    #[test]
    fn full_balancing_fills_all_slots_evenly() {
        let (_, slots) = collect(&balance(100, true), 33);
        for round in slots.chunks(11) {
            assert_eq!(round.iter().collect::<BTreeSet<_>>().len(), 11, "{round:?}");
        }
        assert_ne!(slots[..11], slots[11..22], "the order is random");
    }

    #[test]
    fn starting_parts_can_count() {
        let is_weapon = |s: &Slot| [Slot::RightArm, Slot::LeftArm, Slot::RightBack, Slot::LeftBack].contains(s);
        let (_, slots) = collect(&balance(100, false), 15);
        assert!(slots[..4].iter().all(is_weapon), "{slots:?}");
        assert_eq!(slots[4..].iter().collect::<BTreeSet<_>>().len(), 11, "{slots:?}");
    }

    #[test]
    fn half_of_the_parts_are_balanced_at_50() {
        // Only the FCS slot has nothing. Of the other parts that are left, about 1 in 10 would go there by chance.
        let owned = |p: ItemId| p.category() != Category::Fcs && p.row().is_multiple_of(200);
        let mut random = numbers();
        let drawn = (0..4000).filter_map(|_| draw(owned, &balance(50, true), &mut random));
        let percent = drawn.filter(|p| p.category() == Category::Fcs).count() / 40;
        assert!((50..=59).contains(&percent), "{percent}");
    }

    #[test]
    fn gives_a_needle_only_before_the_ice_worm() {
        let due = |on: &[u32]| needle_due(|f| on.contains(&f));
        assert!(due(&[3429, 3466]));
        assert!(!due(&[3429]) && !due(&[3430, 3466]), "too early, and over");
        let draw = |owned: ItemId, n| draw_needle(|p| p == owned, n);
        assert_eq!([0, 1].map(|n| draw(ItemId(10_010_100), n)), NEEDLES.map(Some));
        assert!(
            NEEDLES.iter().all(|n| draw(*n, 0).is_none() && draw(*n, 1).is_none()),
            "one is enough"
        );
        for needle in NEEDLES {
            assert!(catalogue::name(needle).is_some_and(|n| n.starts_with("VE-60SNA")));
        }
    }

    #[test]
    fn starts_with_any_weapon_but_shields() {
        let count = catalogue::all().len() as u64;
        let drawn: BTreeSet<_> = (0..count).filter_map(|n| draw_start(|_| false, n)).collect();
        let names: BTreeSet<_> = drawn.iter().filter_map(|p| catalogue::name(*p)).collect();
        for name in [
            "EULE/60D (R)",
            "EULE/60D (L)",
            "RF-024 TURNER (R)",
            "HI-32: BU-TT/A",
            "VE-60SNA (R)",
        ] {
            assert!(names.contains(name), "{name}");
        }
        for name in ["SI-24: SU-Q5", "VP-61PB", "VE-61PSA", "VE-60LCA (R)", "VE-60LCA (L)"] {
            assert!(!names.contains(name), "{name}");
        }
        let weapons = |p: &&(ItemId, &str)| p.0.category() == Category::Weapon;
        let shields = catalogue::all().iter().filter(|p| p.0.row() / 1_000_000 == 25).count();
        assert_eq!(shields, 7);
        assert_eq!(
            drawn.len(),
            catalogue::all().iter().filter(weapons).count() - shields - 2
        );
        let turner = ItemId(10_010_100);
        assert!(
            (0..count).all(|n| draw_start(|p| p == turner, n) != Some(turner)),
            "owned"
        );
    }
}
