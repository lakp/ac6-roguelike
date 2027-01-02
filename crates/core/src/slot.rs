//! The slots of an AC, which parts go in each, and how the game numbers them.

use crate::item::{Category, ItemId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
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

impl Slot {
    /// Every AC has something in these. Only tanks have no booster.
    pub const NEVER_EMPTY: [Self; 6] = [
        Self::Head,
        Self::Core,
        Self::Arms,
        Self::Legs,
        Self::Generator,
        Self::Fcs,
    ];

    /// The slot for a part. Core expansions and what is no part have none.
    pub fn of(part: ItemId) -> Option<Self> {
        Some(match (part.category(), part.row() / 1_000_000) {
            (Category::Weapon, 10) => Self::RightArm,
            // Melee weapons and shields only go on the left.
            (Category::Weapon, 15 | 20 | 25) => Self::LeftArm,
            (Category::Weapon, 30) => Self::RightBack,
            (Category::Weapon, 35) => Self::LeftBack,
            (Category::Protector, 50) => Self::Head,
            (Category::Protector, 51) => Self::Core,
            (Category::Protector, 52) => Self::Arms,
            (Category::Protector, 53) => Self::Legs,
            (Category::Generator, _) => Self::Generator,
            (Category::Booster, _) => Self::Booster,
            (Category::Fcs, _) => Self::Fcs,
            _ => return None,
        })
    }

    /// The game's number for it, in `EquipGameData`.
    pub const fn number(self) -> u32 {
        match self {
            Self::LeftArm => 0,
            Self::RightArm => 1,
            Self::LeftBack => 2,
            Self::RightBack => 3,
            Self::Head => 0x12,
            Self::Core => 0x13,
            Self::Arms => 0x14,
            Self::Legs => 0x15,
            Self::Booster => 0x17,
            Self::Generator => 0x18,
            Self::Fcs => 0x19,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue;

    #[test]
    fn every_part_has_a_slot_on_its_side() {
        for (part, name) in catalogue::all() {
            let slot = Slot::of(*part).unwrap();
            if name.ends_with("(L)") {
                assert!([Slot::LeftArm, Slot::LeftBack].contains(&slot), "{name}: {slot:?}");
            } else if name.ends_with("(R)") {
                assert!([Slot::RightArm, Slot::RightBack].contains(&slot), "{name}: {slot:?}");
            }
        }
        assert_eq!(Slot::of(ItemId(75_000_000)), None, "a core expansion");
    }
}
