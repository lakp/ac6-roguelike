//! What a death resets besides the story and the parts, if the settings say so.

use crate::memory::{Memory, u32_at};
use crate::params::Tables;
use std::collections::BTreeSet;
use std::ops::RangeInclusive;

/// Flags for progress that outlasts the story: the endings seen, arena ranks cleared, Loghunt ranks reached, and
/// arena opponents beaten that give a part.
const PROGRESS: [RangeInclusive<u32>; 4] = [6000..=6002, 6050..=6056, 6401..=6415, 6447..=6451];

pub fn progress() -> Vec<u32> {
    PROGRESS.into_iter().flatten().collect()
}

/// The flags of all chests and other pickups. Each comes on for good when it is emptied.
pub fn chests(mem: &impl Memory, tables: &Tables) -> Option<Vec<u32>> {
    /// One for each of up to eight items, and one for all of them.
    const FLAGS: u64 = 0x4C;
    const COUNT: usize = 9;
    /// Where the game has them. The rest are in the range of a mission.
    const RANGE: std::ops::Range<u32> = 4000..5000;
    const MISSIONS: u32 = 2_100_000_000;
    let mut flags = BTreeSet::new();
    for (_, row) in tables.rows(mem, "ItemLotParam")? {
        let numbers = mem.bytes(row + FLAGS, 4 * COUNT)?;
        flags.extend((0..COUNT).filter_map(|i| u32_at(&numbers, 4 * i)));
    }
    let real = |f: &u32| RANGE.contains(f) || (MISSIONS..u32::MAX).contains(f);
    Some(flags.into_iter().filter(real).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::BASE;
    use crate::params::fake::with_tables;

    #[test]
    fn finds_the_flags_of_chests() {
        let lots: &[(i32, &[(usize, i32)])] = &[
            (1, &[(0x4C, 4470), (0x6C, 0)]),
            (2, &[(0x50, 4001), (0x6C, 4470)]),
            (3, &[(0x4C, -1), (0x6C, 2_106_403_956)]),
            // Should the table's layout ever change, the story's flags are not at risk.
            (4, &[(0x4C, 3122)]),
        ];
        let m = with_tables(&[("ItemLotParam", lots)]);
        let chests = chests(&m, &Tables::read(&m, BASE).unwrap());
        assert_eq!(chests.unwrap(), [4001, 4470, 2_106_403_956]);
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
