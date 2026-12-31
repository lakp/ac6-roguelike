//! Keeps some of the garage's menus locked.

use crate::memory::Memory;
use crate::params::{Change, Tables, Unlock};

/// Rows of `UnlockParam_MenuCommand`. Each has the condition for one entry of a menu.
const LOCKED: [(u32, &str); 6] = [
    (10_050, "shop"),
    (10_051, "shop, buy"),
    (10_052, "shop, sell"),
    (10_053, "shop, try on"),
    (10_072, "replay missions"),
    (10_100, "training"),
];

/// Met while an event flag is on.
const FLAG: u32 = 2;
/// The flags around this one belong to menus. The game never turns on this one.
pub const NEVER: u32 = 3198;

/// What to change so that these menus stay locked. Changes made before are left out.
pub fn locks(mem: &impl Memory, tables: &Tables) -> Result<Vec<Change>, String> {
    const TABLE: &str = "UnlockParam_MenuCommand";
    const REFERENCE: u64 = 0x4;
    let rows = tables.rows(mem, TABLE).ok_or(format!("{TABLE} is missing"))?;
    let mut changes = Vec::new();
    for (id, menu) in LOCKED {
        let (_, row) = rows
            .iter()
            .find(|r| r.0 == id)
            .ok_or(format!("{TABLE} has no row {id}"))?;
        let unlock = Unlock::read(mem, *row).filter(|u| u.kind == FLAG);
        let unlock = unlock.ok_or(format!("{TABLE} {id} does not go by a flag"))?;
        if unlock.reference != NEVER {
            changes.push(Change {
                address: row + REFERENCE,
                old: unlock.reference as i32,
                new: NEVER as i32,
                place: format!("{TABLE} {id} ({menu})"),
            });
        }
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::BASE;
    use crate::params::fake::{Row, with_tables};

    const ROWS: [Row; 8] = [
        (10_000, &[(0, 2), (4, 3123)]),
        (10_050, &[(0, 2), (4, 3127)]),
        (10_051, &[(0, 2), (4, 3127)]),
        (10_052, &[(0, 2), (4, 3127)]),
        (10_053, &[(0, 2), (4, 3127)]),
        (10_072, &[(0, 2), (4, 3134)]),
        (10_080, &[(0, 2), (4, 3131)]),
        (10_100, &[(0, 2), (4, 3123)]),
    ];

    #[test]
    fn locks_these_menus_and_no_others() {
        let mut m = with_tables(&[("UnlockParam_MenuCommand", &ROWS)]);
        let tables = Tables::read(&m, BASE).unwrap();
        let all = locks(&m, &tables).unwrap();
        assert_eq!(all.len(), 6);
        for c in &all {
            assert_eq!(m.i32(c.address), Some(c.old));
            m.put_i32((c.address - BASE) as usize, c.new);
        }
        let flags = tables.rows(&m, "UnlockParam_MenuCommand").unwrap().into_iter();
        let flags: Vec<_> = flags.map(|r| Unlock::read(&m, r.1).unwrap()).collect();
        assert!(flags.iter().all(|u| u.kind == FLAG));
        let flags: Vec<_> = flags.iter().map(|u| u.reference).collect();
        assert_eq!(flags, [3123, NEVER, NEVER, NEVER, NEVER, NEVER, 3131, NEVER]);
        assert_eq!(locks(&m, &tables), Ok(vec![]), "nothing left to do");
    }

    #[test]
    fn changes_nothing_if_a_row_is_not_as_expected() {
        let mut other = ROWS;
        other[7] = (10_100, &[(0, 5), (4, 2010)]);
        for (rows, why) in [
            (&ROWS[..7], "no row 10100"),
            (&other[..], "10100 does not go by a flag"),
        ] {
            let m = with_tables(&[("UnlockParam_MenuCommand", rows)]);
            let error = locks(&m, &Tables::read(&m, BASE).unwrap()).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
    }
}
