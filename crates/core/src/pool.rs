//! Which parts the random system hands out.

use crate::catalogue;
use crate::item::{Category, ItemId};

/// Handed out by the game as usual, so never at random.
const EXEMPT: [u32; 2] = [30_270_000, 35_270_000]; // VE-60SNA, right and left

fn is_exempt(part: ItemId) -> bool {
    part.category() == Category::Weapon && EXEMPT.contains(&part.row())
}

/// Whether the game may give this at a fixed point in the story. Parts come from the random system
/// instead; other items are not its business.
pub fn may_be_fixed(item: ItemId) -> bool {
    let is_part = matches!(
        item.category(),
        Category::Weapon | Category::Protector | Category::Generator | Category::Booster | Category::Fcs
    );
    !is_part || is_exempt(item)
}

/// A part the player does not own, picked by a random number. `None` if they own everything.
pub fn draw(owned: impl Fn(ItemId) -> bool, random: u64) -> Option<ItemId> {
    let pool: Vec<_> = catalogue::all()
        .iter()
        .map(|p| p.0)
        .filter(|p| !is_exempt(*p) && !owned(*p))
        .collect();
    let pick = random.checked_rem(pool.len() as u64)?;
    pool.get(pick as usize).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn only_the_exempt_parts_may_be_fixed() {
        // JAILBREAK, ALBA and C3 heads, and a weapon, generator, booster and FCS from the training.
        let parts = [
            (1, 50_900_000),
            (1, 50_080_200),
            (1, 50_000_300),
            (0, 10_020_100),
            (5, 65_010_200),
            (6, 60_020_000),
            (7, 70_010_300),
        ];
        for (category, row) in parts {
            assert!(!may_be_fixed(ItemId::from_lot(category, row)));
        }
        assert!(may_be_fixed(ItemId::from_lot(0, 30_270_000)));
        assert!(may_be_fixed(ItemId::from_lot(4, 13_021_500)), "not a part");
    }

    #[test]
    fn reaches_every_part_but_the_exempt_ones() {
        let mut owned = BTreeSet::new();
        while let Some(part) = draw(|p| owned.contains(&p), 12_345) {
            assert!(owned.insert(part), "{part} drawn twice");
        }
        assert_eq!(owned.len(), catalogue::all().len() - 2);
        assert!(
            owned.contains(&ItemId::from_lot(1, 50_000_300)),
            "C3 parts are in the pool"
        );
        assert!(!owned.contains(&ItemId::from_lot(0, 35_270_000)));
    }
}
