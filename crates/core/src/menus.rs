//! Keeps some of the garage's menus locked, and opens others early for testing.

use crate::memory::Memory;
use crate::params::{Change, Tables, Unlock};
use crate::pause::STORY;

/// Rows of `UnlockParam_MenuCommand`. Each has the condition for one entry of a menu.
const LOCKED: [(u32, &str); 5] = [
    (10_050, "shop"),
    (10_051, "shop, buy"),
    (10_052, "shop, sell"),
    (10_053, "shop, try on"),
    (10_100, "training"),
];
const REPLAY: (u32, &str) = (10_072, "replay missions");

/// Met while an event flag is on.
const FLAG: u32 = 2;
/// The flags around this one belong to menus. The game never turns on this one.
const NEVER: u32 = 3198;

/// More rows of that table, for what `opens_arena` opens.
const ARENA: [(u32, &str); 2] = [(10_063, "arena"), (10_080, "OS Tuning")];
/// On from the first visit to the garage. It unlocks Assembly.
const IN_GARAGE: u32 = 3123;

const MENUS: &str = "UnlockParam_MenuCommand";

/// What to change so that these menus stay locked, `replay` included if it is set.
pub fn locks(mem: &impl Memory, tables: &Tables, replay: bool) -> Result<Vec<Change>, String> {
    let mut changes = point(mem, tables, &LOCKED, NEVER)?;
    if replay {
        changes.extend(point(mem, tables, &[REPLAY], NEVER)?);
    }
    Ok(changes)
}

/// Every mission of the story in the game's order, as rows of `MissionParam`. The others are the garage, training and the
/// arena.
pub fn story_missions(mem: &impl Memory, tables: &Tables) -> Result<Vec<i32>, String> {
    const ORDER: u64 = 0x11A;
    let rows = rows(mem, tables, "MissionParam")?.into_iter();
    let mut story: Vec<_> = rows.filter(|r| STORY.contains(&(r.0 as i32))).collect();
    story.sort_by_key(|(_, row)| mem.bytes(row + ORDER, 2).map(|b| u16::from_le_bytes([b[0], b[1]])));
    Ok(story.into_iter().map(|r| r.0 as i32).collect())
}

/// What to change so that OS Tuning and the arena, with every opponent, are open from the first visit to the garage.
pub fn opens_arena(mem: &impl Memory, tables: &Tables) -> Result<Vec<Change>, String> {
    const OPPONENTS: &str = "UnlockParam_NpAcArena";
    let mut changes = point(mem, tables, &ARENA, IN_GARAGE)?;
    for (id, row) in rows(mem, tables, OPPONENTS)? {
        changes.push(change(mem, row, IN_GARAGE, format!("{OPPONENTS} {id}"))?);
    }
    Ok(changes)
}

fn rows(mem: &impl Memory, tables: &Tables, table: &str) -> Result<Vec<(u32, u64)>, String> {
    tables.rows(mem, table).ok_or(format!("{table} is missing"))
}

/// Has these menus go by this flag.
fn point(mem: &impl Memory, tables: &Tables, menus: &[(u32, &str)], flag: u32) -> Result<Vec<Change>, String> {
    let rows = rows(mem, tables, MENUS)?;
    let mut changes = Vec::new();
    for (id, menu) in menus {
        let (_, row) = rows
            .iter()
            .find(|r| r.0 == *id)
            .ok_or(format!("{MENUS} has no row {id}"))?;
        changes.push(change(mem, *row, flag, format!("{MENUS} {id} ({menu})"))?);
    }
    Ok(changes)
}

/// Has one row go by this flag.
fn change(mem: &impl Memory, row: u64, flag: u32, place: String) -> Result<Change, String> {
    const REFERENCE: u64 = 0x4;
    let unlock = Unlock::read(mem, row).filter(|u| u.kind == FLAG);
    let unlock = unlock.ok_or(format!("{place} does not go by a flag"))?;
    Ok(Change {
        address: row + REFERENCE,
        old: unlock.reference as i32,
        new: flag as i32,
        place,
    })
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
        assert_eq!(locks(&m, &tables, false).unwrap().len(), 5, "all but replays");
        let all = locks(&m, &tables, true).unwrap();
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
    }

    #[test]
    fn story_missions_are_in_order_without_the_garage_training_and_the_arena() {
        let rows: [Row; 8] = [
            (0, &[]),
            (2010, &[(0x11A, 0x3E8)]),
            (2025, &[(0x11A, 0x514)]),
            (6020, &[(0x11A, 0x14C8)]),
            (7990, &[(0x11A, 0xC94)]),
            (9001, &[]),
            (9415, &[]),
            (99_990_022, &[]),
        ];
        let m = with_tables(&[("MissionParam", &rows)]);
        let missions = story_missions(&m, &Tables::read(&m, BASE).unwrap());
        assert_eq!(missions, Ok(vec![2010, 2025, 7990, 6020]));
    }

    #[test]
    fn opens_the_arena_and_every_opponent() {
        const MORE: &[Row] = &[
            (10_063, &[(0, 2), (4, 3130)]),
            (10_070, &[(0, 2), (4, 3122)]),
            (10_080, &[(0, 2), (4, 3131)]),
        ];
        const OPPONENTS: &[Row] = &[
            (100, &[(0, 2), (4, 3130)]),
            (128, &[(0, 2), (4, 3155)]),
            (211, &[(0, 2), (4, 6017)]),
        ];
        let m = with_tables(&[("UnlockParam_MenuCommand", MORE), ("UnlockParam_NpAcArena", OPPONENTS)]);
        let tables = Tables::read(&m, BASE).unwrap();
        let all = opens_arena(&m, &tables).unwrap();
        let old: Vec<_> = all.iter().map(|c| c.old).collect();
        assert_eq!(old, [3130, 3131, 3130, 3155, 6017]);
        // Rewards go by other tables and by who was beaten, so first wins still earn them.
        let tables_changed = ["UnlockParam_MenuCommand ", "UnlockParam_NpAcArena "];
        assert!(
            all.iter()
                .all(|c| tables_changed.iter().any(|t| c.place.starts_with(t)))
        );
        assert!(all.iter().all(|c| c.new == IN_GARAGE as i32));

        let m = with_tables(&[("UnlockParam_MenuCommand", MORE)]);
        let error = opens_arena(&m, &Tables::read(&m, BASE).unwrap()).unwrap_err();
        assert_eq!(error, "UnlockParam_NpAcArena is missing");
    }

    #[test]
    fn changes_nothing_if_a_row_is_not_as_expected() {
        let mut other = ROWS;
        other[7] = (10_100, &[(0, 5), (4, 2010)]);
        for (rows, why) in [
            (&ROWS[..7], "no row 10100"),
            (&other[..], "10100 (training) does not go by a flag"),
        ] {
            let m = with_tables(&[("UnlockParam_MenuCommand", rows)]);
            let error = locks(&m, &Tables::read(&m, BASE).unwrap(), true).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
    }
}
