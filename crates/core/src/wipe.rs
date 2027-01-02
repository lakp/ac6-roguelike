//! What a death resets besides the story and the parts, if the settings say so.

use crate::flags::{ARENA_RANKS_CLEARED, ARENA_REWARDS, CHESTS, ENDINGS_SEEN, LOGHUNT_RANKS, MISSIONS};
use crate::memory::{Memory, u32_at};
use crate::params::{Tables, lot_part};
use std::collections::BTreeSet;

/// The flags for progress that outlasts the story.
pub fn progress() -> Vec<u32> {
    let all = [ENDINGS_SEEN, ARENA_RANKS_CLEARED, LOGHUNT_RANKS, ARENA_REWARDS];
    all.into_iter().flatten().collect()
}

/// The flags of all chests that hold a part. Archive data and other pickups stay collected.
pub fn chests(mem: &impl Memory, tables: &Tables) -> Option<Vec<u32>> {
    /// One for each of up to eight items, and one for all of them.
    const FLAGS: u64 = 0x4C;
    const COUNT: usize = 9;
    let mut flags = BTreeSet::new();
    for (_, row) in tables.rows(mem, "ItemLotParam")? {
        if lot_part(mem, row).is_none() {
            continue;
        }
        let numbers = mem.bytes(row + FLAGS, 4 * COUNT)?;
        flags.extend((0..COUNT).filter_map(|i| u32_at(&numbers, 4 * i)));
    }
    let real = |f: &u32| CHESTS.contains(f) || (MISSIONS..u32::MAX).contains(f);
    Some(flags.into_iter().filter(real).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::BASE;
    use crate::params::fake::with_tables;

    #[test]
    fn finds_the_flags_of_chests_with_parts() {
        let lots: &[(i32, &[(usize, i32)])] = &[
            // MELANDER heads.
            (1, &[(0x4, 50_000_000), (0x24, 1), (0x4C, 4470), (0x6C, 0)]),
            (2, &[(0x4, 50_000_000), (0x24, 1), (0x50, 4001), (0x6C, 4470)]),
            (3, &[(0x4, 50_000_000), (0x24, 1), (0x4C, -1), (0x6C, 2_102_403_010)]),
            // Should the table's layout ever change, the story's flags are not at risk.
            (4, &[(0x4, 50_000_000), (0x24, 1), (0x4C, 3122)]),
            // Archive data.
            (5, &[(0x4, 13_021_960), (0x24, 4), (0x4C, 4196)]),
        ];
        let m = with_tables(&[("ItemLotParam", lots)]);
        let chests = chests(&m, &Tables::read(&m, BASE).unwrap());
        assert_eq!(chests.unwrap(), [4001, 4470, 2_102_403_010]);
        let other = with_tables(&[("Other", lots)]);
        assert!(super::chests(&other, &Tables::read(&other, BASE).unwrap()).is_none());
    }

    #[test]
    fn leaves_the_story_to_the_game() {
        let flags = progress();
        assert!([6000, 6056, 6401, 6415, 6451].iter().all(|f| flags.contains(f)));
        assert!(!flags.iter().any(|f| (..6000).contains(f)));
    }
}
