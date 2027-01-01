//! Which parts the random system hands out.

use crate::catalogue;
use crate::item::{Category, ItemId};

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

/// How likely each kind of part is, compared to the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Odds {
    pub weapon: u32,
    pub frame: u32,
    pub internal: u32,
    /// Favor the slots the player owns the fewest parts for.
    pub balance_slots: bool,
}

impl Default for Odds {
    fn default() -> Self {
        Self {
            weapon: 40,
            frame: 35,
            internal: 25,
            balance_slots: true,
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

const WEAPONS: &[Slot] = &[Slot::RightArm, Slot::LeftArm, Slot::RightBack, Slot::LeftBack];
const FRAMES: &[Slot] = &[Slot::Head, Slot::Core, Slot::Arms, Slot::Legs];
const INTERNALS: &[Slot] = &[Slot::Generator, Slot::Booster, Slot::Fcs];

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

/// A part the player does not own, picked with random numbers. `None` if they own every part that
/// the odds allow.
pub fn draw(owned: impl Fn(ItemId) -> bool, odds: &Odds, mut random: impl FnMut() -> u64) -> Option<ItemId> {
    let parts: Vec<_> = catalogue::all()
        .iter()
        .filter_map(|p| Some((slot(p.0)?, p.0, owned(p.0))))
        .collect();
    let left = |slots: &[Slot]| {
        let left = parts.iter().filter(|(slot, _, owned)| slots.contains(slot) && !owned);
        left.map(|p| p.1).collect::<Vec<_>>()
    };
    let mut kinds = vec![(WEAPONS, odds.weapon), (FRAMES, odds.frame), (INTERNALS, odds.internal)];
    kinds.retain(|(slots, weight)| *weight > 0 && !left(slots).is_empty());
    let total: u64 = kinds.iter().map(|k| u64::from(k.1)).sum();
    let mut at = random().checked_rem(total)?;
    let (kind, _) = kinds.into_iter().find(|(_, weight)| {
        let here = at < u64::from(*weight);
        at = at.saturating_sub(u64::from(*weight));
        here
    })?;

    let mut slots = kind.to_vec();
    if odds.balance_slots {
        let count = |slot: &Slot| parts.iter().filter(|p| p.0 == *slot && p.2).count();
        slots.retain(|s| !left(&[*s]).is_empty());
        let fewest = slots.iter().map(count).min()?;
        slots.retain(|s| count(s) == fewest);
        slots = vec![pick(&slots, random())?];
    }
    pick(&left(&slots), random())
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
    use std::collections::{BTreeMap, BTreeSet};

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

    /// Draws up to this many parts, one after another, and returns how many there are per slot.
    fn collect(odds: &Odds, most: usize) -> (BTreeSet<ItemId>, BTreeMap<Slot, usize>) {
        let (mut owned, mut slots, mut random) = (BTreeSet::new(), BTreeMap::new(), numbers());
        while owned.len() < most
            && let Some(part) = draw(|p| owned.contains(&p), odds, &mut random)
        {
            assert!(owned.insert(part), "{part} drawn twice");
            *slots.entry(slot(part).unwrap()).or_default() += 1;
        }
        (owned, slots)
    }

    #[test]
    fn every_part_has_a_slot() {
        assert!(catalogue::all().iter().all(|p| slot(p.0).is_some()));
    }

    #[test]
    fn reaches_every_part() {
        for balance_slots in [true, false] {
            let odds = Odds {
                balance_slots,
                ..Odds::default()
            };
            let (owned, _) = collect(&odds, usize::MAX);
            assert_eq!(owned.len(), catalogue::all().len());
            assert!(
                owned.contains(&ItemId::from_lot(1, 50_000_300)),
                "C3 parts are in the pool"
            );
            assert!(NEEDLES.iter().all(|n| owned.contains(n)));
        }
    }

    #[test]
    fn follows_the_odds() {
        let odds = Odds::default();
        let mut random = numbers();
        let mut drawn = [0; 3];
        for _ in 0..4000 {
            let slot = slot(draw(|_| false, &odds, &mut random).unwrap()).unwrap();
            let kind = [WEAPONS, FRAMES, INTERNALS].iter().position(|k| k.contains(&slot));
            drawn[kind.unwrap()] += 1;
        }
        for (count, percent) in drawn.into_iter().zip([40, 35, 25]) {
            assert!((percent - 3..=percent + 3).contains(&(count / 40)), "{drawn:?}");
        }
    }

    #[test]
    fn zero_means_never() {
        let odds = Odds {
            weapon: 0,
            frame: u32::MAX,
            internal: u32::MAX,
            balance_slots: false,
        };
        let (_, slots) = collect(&odds, usize::MAX);
        assert_eq!(slots.values().sum::<usize>(), 84 + 36);
        assert!(slots.keys().all(|s| !WEAPONS.contains(s)));
    }

    #[test]
    fn balancing_keeps_slots_level() {
        let frames = Odds {
            weapon: 0,
            internal: 0,
            ..Odds::default()
        };
        let (_, slots) = collect(&frames, 14);
        assert_eq!(slots.len(), 4);
        assert!(slots.values().all(|n| (3..=4).contains(n)), "{slots:?}");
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
