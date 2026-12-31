//! Which parts the random system hands out.

use crate::catalogue;
use crate::item::{Category, ItemId};

/// Handed out by the game as usual, so never at random.
const EXEMPT: [u32; 2] = [30_270_000, 35_270_000]; // VE-60SNA, right and left

fn is_exempt(part: ItemId) -> bool {
    part.category() == Category::Weapon && EXEMPT.contains(&part.row())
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
