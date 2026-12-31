//! Item IDs as the inventory stores them: category in the top four bits, param row ID below.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ItemId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Weapon,
    Protector,
    Accessory,
    Goods,
    Generator,
    Booster,
    Fcs,
    Unknown,
}

impl ItemId {
    pub const fn category(self) -> Category {
        match self.0 >> 28 {
            0 => Category::Weapon,
            1 => Category::Protector,
            2 => Category::Accessory,
            4 => Category::Goods,
            5 => Category::Generator,
            6 => Category::Booster,
            7 => Category::Fcs,
            _ => Category::Unknown,
        }
    }

    pub const fn row(self) -> u32 {
        self.0 & 0x0FFF_FFFF
    }

    /// Combines an item lot's category column and row ID.
    pub const fn from_lot(category: u8, row: u32) -> Self {
        Self(((category as u32) << 28) | (row & 0x0FFF_FFFF))
    }
}

impl fmt::Display for ItemId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = crate::catalogue::name(*self).unwrap_or("?");
        write!(f, "{:?} {} \"{name}\" ({:#010x})", self.category(), self.row(), self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_category_and_row() {
        // AG-J-098 JOSO: generator row 65000000.
        let joso = ItemId(0x53DF_D240);
        assert_eq!((joso.category(), joso.row()), (Category::Generator, 65_000_000));
        assert_eq!(ItemId::from_lot(5, 65_000_000), joso);
    }
}
