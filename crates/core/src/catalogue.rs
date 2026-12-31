//! Names of the obtainable parts.
//!
//! `parts.tsv` is derived from `partnames.h` in the MIT-licensed Armored Core 6
//! Archipelago mod; see NOTICE.md.

use crate::item::ItemId;
use std::sync::LazyLock;

static PARTS: LazyLock<Vec<(ItemId, &'static str)>> = LazyLock::new(|| {
    let mut parts: Vec<_> = include_str!("parts.tsv")
        .lines()
        .filter_map(|line| {
            let (id, name) = line.split_once('\t')?;
            Some((ItemId(u32::from_str_radix(id, 16).ok()?), name))
        })
        .collect();
    parts.sort_unstable();
    parts
});

pub fn all() -> &'static [(ItemId, &'static str)] {
    &PARTS
}

pub fn name(id: ItemId) -> Option<&'static str> {
    PARTS.binary_search_by_key(&id, |p| p.0).ok().map(|i| PARTS[i].1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_parses_and_is_unique() {
        assert_eq!(all().len(), include_str!("parts.tsv").lines().count());
        assert!(all().windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn contains_the_parts_the_rules_name() {
        for (cat, row, expected) in [
            (1, 50_900_000, "AH-J-124/RC JAILBREAK"),
            (1, 51_900_000, "AC-J-120/RC JAILBREAK"),
            (1, 52_900_000, "AA-J-123/RC JAILBREAK"),
            (1, 53_900_000, "AL-J-121/RC JAILBREAK"),
            (5, 65_000_000, "AG-J-098 JOSO"),
            (6, 60_070_400, "BST-G1/P10"),
            (7, 70_000_000, "FCS-G1/P01"),
            (1, 50_000_300, "HD-012 MELANDER C3"),
            (1, 51_000_300, "BD-012 MELANDER C3"),
            (1, 51_000_100, "CS-5000 MAIN DISH"),
            (0, 30_270_000, "VE-60SNA (R)"),
            (0, 35_270_000, "VE-60SNA (L)"),
        ] {
            assert_eq!(name(ItemId::from_lot(cat, row)), Some(expected));
        }
    }
}
