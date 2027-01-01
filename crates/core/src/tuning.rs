//! OS Tuning: the levels that the player has bought with OST chips.

use crate::inventory::PLAYER_GAME_DATA;
use crate::item::ItemId;
use crate::memory::{Memory, u32_at};

const COUNT: usize = 20;
/// The core expansions. The game keeps them as weapons without a name, and their levels from this one on.
const FIRST_EXPANSION: usize = 12;
const EXPANSIONS: [ItemId; 4] = [
    ItemId::from_lot(0, 75_000_000), // Assault Armor
    ItemId::from_lot(0, 75_010_000), // Pulse Armor
    ItemId::from_lot(0, 75_020_000), // Pulse Protection
    ItemId::from_lot(0, 75_030_000), // Terminal Armor
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tuning {
    /// Address of the levels. What follows them says whether all are at their highest.
    pub address: u64,
    pub levels: [u32; COUNT],
}

impl Tuning {
    /// The levels, and whether all are at their highest.
    pub const SIZE: usize = 4 * COUNT + 1;

    /// Fails if these cannot be levels, because then they would be something else.
    pub fn read(mem: &impl Memory, game_data_man: u64) -> Option<Self> {
        const TUNING: u64 = 0x1368;
        const HIGHEST: u32 = 5;
        let address = mem.ptr(mem.ptr(game_data_man + PLAYER_GAME_DATA)? + TUNING)?;
        let raw = mem.bytes(address, Self::SIZE)?;
        let mut levels = [0; COUNT];
        for (i, level) in levels.iter_mut().enumerate() {
            *level = u32_at(&raw, 4 * i).filter(|l| *l <= HIGHEST)?;
        }
        Some(Self { address, levels })
    }

    /// Whether this is a core expansion that the player has not bought. They can only have it after a reset.
    pub fn lacks(&self, item: ItemId) -> bool {
        let expansion = EXPANSIONS.iter().position(|e| *e == item);
        expansion.is_some_and(|e| self.levels[FIRST_EXPANSION + e] == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::{BASE, FakeMemory};

    #[test]
    fn reads_levels_and_knows_the_expansions() {
        let mut m = FakeMemory::new(0x2000);
        m.put_ptr(0x8, 0x100);
        m.put_ptr(0x100 + 0x1368, 0x1800);
        m.put_i32(0x1800, 5);
        m.put_i32(0x1800 + 0x34, 2);
        let tuning = Tuning::read(&m, BASE).unwrap();
        assert_eq!(
            (tuning.address, tuning.levels[0], tuning.levels[13]),
            (BASE + 0x1800, 5, 2)
        );
        let lacks = [75_000_000, 75_010_000, 75_020_000, 75_030_000, 10_000_000].map(|i| tuning.lacks(ItemId(i)));
        assert_eq!(lacks, [true, false, true, true, false]);

        m.put_i32(0x1800 + 0x4C, 6);
        assert_eq!(Tuning::read(&m, BASE), None, "something else");
        assert_eq!(Tuning::read(&FakeMemory::new(0x200), BASE), None);
    }
}
