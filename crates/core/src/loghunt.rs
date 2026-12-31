//! Which Loghunt rewards the player still has to get.
//!
//! The game goes by the inventory, where it never finds a part that was replaced. The save has a
//! flag for each rank, which the garage turns on when the player first comes back with that rank.

use crate::flags::Snapshot;
use crate::item::ItemId;
use crate::memory::Memory;
use crate::params::{Tables, Unlock};
use std::collections::{BTreeMap, BTreeSet};

const RANKS: u32 = 15;

/// The flag that comes on in the garage after the results that showed a rank's reward.
fn flag(rank: u32) -> u32 {
    6400 + rank
}

/// The parts that Loghunt ranks give, by row ID. Those are unique among all kinds of parts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ranks(BTreeMap<u32, u32>);

impl Ranks {
    /// Each part on sale with the condition for getting it as a reward, if it has one.
    pub fn conditions(mem: &impl Memory, tables: &Tables) -> Option<Vec<(u32, Unlock)>> {
        const PART: u64 = 0x0;
        const REWARD_CONDITION: u64 = 0x10;
        let number = |at| mem.i32(at).and_then(|n| u32::try_from(n).ok());
        let conditions: BTreeMap<_, _> = tables.rows(mem, "UnlockParam_Equipment")?.into_iter().collect();
        let parts = tables.rows(mem, "EquipmentLineupParam")?.into_iter();
        let parts = parts.filter_map(|(_, row)| {
            let condition = number(row + REWARD_CONDITION).filter(|c| *c != 0)?;
            Some((number(row + PART)?, Unlock::read(mem, *conditions.get(&condition)?)?))
        });
        Some(parts.collect())
    }

    pub fn new(conditions: &[(u32, Unlock)]) -> Self {
        /// Met from a certain rank on.
        const RANK: u32 = 4;
        let ranks = || conditions.iter().filter(|(_, c)| c.kind == RANK);
        // It is not known whether the game counts ranks from 0, but the first one has a reward.
        let first = ranks().map(|(_, c)| c.reference).min().unwrap_or_default();
        let ranks = ranks().map(|(part, c)| (*part, c.reference - first + 1));
        Self(ranks.filter(|(_, rank)| *rank <= RANKS).collect())
    }

    pub fn of(&self, part: ItemId) -> Option<u32> {
        self.0.get(&part.row()).copied()
    }

    /// Parts and their ranks, in the order of the ranks.
    pub fn list(&self) -> Vec<(u32, u32)> {
        let mut list: Vec<_> = self.0.iter().map(|(part, rank)| (*rank, *part)).collect();
        list.sort_unstable();
        list
    }

    /// Ranks whose flags came on between two moments of the same game.
    fn new_flags(&self, old: &Snapshot, now: &Snapshot) -> Vec<u32> {
        /// Loading a save turns this on together with all others. It then stays on.
        const MISSION_MENU: u32 = 3122;
        if !old.is_set(MISSION_MENU) {
            return Vec::new();
        }
        let ranks: BTreeSet<_> = self.0.values().copied().collect();
        let new = |rank: &u32| now.is_set(flag(*rank)) && !old.is_set(flag(*rank));
        ranks.into_iter().filter(new).collect()
    }
}

/// A part whose condition is met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reached {
    pub part: ItemId,
    /// Whether the game would give it, because the player does not own it.
    pub missing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reward {
    /// All parts of a rank count as one reward.
    Rank(u32),
    /// A part that does not depend on the rank.
    Part(ItemId),
}

/// The rewards given since the save was loaded. The flags follow later.
#[derive(Clone, Debug, Default)]
pub struct Given(BTreeSet<Reward>);

impl Given {
    pub const fn new() -> Self {
        Self(BTreeSet::new())
    }

    pub fn forget(&mut self) {
        self.0.clear();
    }

    /// The rewards to give during the results, each with a part it is for. Counts them as given.
    /// `is_set` reads a flag, if that is possible.
    pub fn during_results(
        &mut self,
        ranks: &Ranks,
        reached: &[Reached],
        is_set: impl Fn(u32) -> Option<bool>,
    ) -> Vec<(Reward, ItemId)> {
        let due = reached.iter().filter_map(|r| {
            let (reward, due) = match ranks.of(r.part) {
                Some(rank) => (Reward::Rank(rank), is_set(flag(rank)).map_or(r.missing, |on| !on)),
                None => (Reward::Part(r.part), r.missing),
            };
            (due && self.0.insert(reward)).then_some((reward, r.part))
        });
        due.collect()
    }

    /// The ranks reached in a mission without a results screen. Counts them as given.
    pub fn without_results(&mut self, ranks: &Ranks, old: &Snapshot, now: &Snapshot) -> Vec<u32> {
        let new = ranks.new_flags(old, now).into_iter();
        new.filter(|rank| self.0.insert(Reward::Rank(*rank))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::{BASE, FakeMemory};

    const MIND_ALPHA: ItemId = ItemId(0x131A_3850);
    const JVLN_RIGHT: ItemId = ItemId(10_170_000);
    const JVLN_LEFT: ItemId = ItemId(15_170_000);
    const OTHER: ItemId = ItemId(10_110_200);

    fn ranks(first: u32) -> Ranks {
        let unlock = |kind, reference| Unlock { kind, reference };
        Ranks::new(&[
            (MIND_ALPHA.row(), unlock(4, first)),
            (JVLN_RIGHT.row(), unlock(4, first + 1)),
            (JVLN_LEFT.row(), unlock(4, first + 1)),
            (OTHER.row(), unlock(2, 0)),
            (99, unlock(4, first + 15)),
        ])
    }

    fn reached(parts: &[ItemId], missing: bool) -> Vec<Reached> {
        parts.iter().map(|part| Reached { part: *part, missing }).collect()
    }

    #[test]
    fn numbers_ranks_from_one() {
        for first in [0, 1] {
            let r = ranks(first);
            let of = [MIND_ALPHA, JVLN_RIGHT, JVLN_LEFT, OTHER, ItemId(99)].map(|p| r.of(p));
            assert_eq!(of, [Some(1), Some(2), Some(2), None, None]);
        }
        assert_eq!(Ranks::new(&[]), Ranks::default());
    }

    #[test]
    fn reads_the_conditions_from_the_tables() {
        let mut m = FakeMemory::new(0x2000);
        m.put_ptr(0x18, 0x100);
        m.put_ptr(0x20, 0x110);
        // Each table: name, ID of the first row, and the numbers in each of its rows.
        let lineup: &[[i32; 5]] = &[[10_110_200, 5, 0, 0, 0], [52_050_000, 5, 0, 1, 7], [1, 5, 0, 1, 99]];
        let unlock: &[[i32; 5]] = &[[4, 1, 0, 0, 0]];
        let tables = [
            ("EquipmentLineupParam", 1000, lineup),
            ("UnlockParam_Equipment", 7, unlock),
        ];
        for (i, (name, first, rows)) in tables.into_iter().enumerate() {
            let (res, text, table) = (0x200 + i * 0x100, 0x400 + i * 0x100, 0x800 + i * 0x800);
            m.put_ptr(0x100 + i * 8, res);
            m.put_ptr(res + 0x18, text);
            m.put_i32(res + 0x28, name.len() as i32);
            let utf16: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            m.put(text, &utf16);
            m.put_ptr(res + 0x80, res + 0x10);
            m.put_ptr(res + 0x90, table);
            m.put(table + 0x0A, &[rows.len() as u8]);
            for (n, row) in rows.iter().enumerate() {
                let data = 0x200 + n * 0x20;
                m.put_i32(table + 0x40 + n * 0x18, first + n as i32);
                m.put_i32(table + 0x48 + n * 0x18, data as i32);
                for (k, number) in row.iter().enumerate() {
                    m.put_i32(table + data + 4 * k, *number);
                }
            }
        }
        let conditions = Ranks::conditions(&m, &Tables::read(&m, BASE).unwrap()).unwrap();
        let rank = Unlock { kind: 4, reference: 1 };
        assert_eq!(conditions, [(MIND_ALPHA.row(), rank)]);
        assert_eq!(Ranks::new(&conditions).list(), [(1, MIND_ALPHA.row())]);
    }

    #[test]
    fn a_rank_gives_one_reward_until_its_flag_is_on() {
        let (ranks, mut given) = (ranks(1), Given::new());
        let all = reached(&[MIND_ALPHA, JVLN_RIGHT, JVLN_LEFT], true);
        let mut due = |reached: &[Reached], on: &[u32]| {
            let due = given.during_results(&ranks, reached, |f| Some(on.contains(&f)));
            due.into_iter().map(|d| d.0).collect::<Vec<_>>()
        };
        assert_eq!(due(&all[..1], &[]), [Reward::Rank(1)]);
        assert_eq!(due(&all[..1], &[]), [], "two missions in a row, no garage in between");
        assert_eq!(due(&all, &[6401]), [Reward::Rank(2)], "right and left are one reward");
        assert_eq!(due(&all, &[6401, 6402]), []);
        given.forget();
        let after_restart = given.during_results(&ranks, &all, |f| Some(f <= 6402));
        assert_eq!(after_restart, []);
    }

    #[test]
    fn owning_the_part_does_not_cost_the_reward() {
        let due = |flag| Given::new().during_results(&ranks(1), &reached(&[MIND_ALPHA], false), |_| flag);
        assert_eq!(due(Some(false)), [(Reward::Rank(1), MIND_ALPHA)]);
        assert_eq!(due(None), [], "without the flag, the inventory decides");
    }

    #[test]
    fn other_parts_go_by_the_inventory() {
        let mut given = Given::new();
        let mut due = |missing| given.during_results(&ranks(1), &reached(&[OTHER], missing), |_| Some(false));
        assert_eq!(due(false), []);
        assert_eq!(due(true), [(Reward::Part(OTHER), OTHER)]);
        assert_eq!(due(true), []);
    }

    #[test]
    fn ranks_without_results_are_noticed_in_the_garage() {
        let (ranks, mut given) = (ranks(1), Given::new());
        let mut new = |old: &[u32], now: &[u32]| given.without_results(&ranks, &Snapshot::of(old), &Snapshot::of(now));
        assert_eq!(new(&[], &[3122, 6401]), [], "a save was loaded");
        assert_eq!(new(&[3122, 6401], &[]), [], "back to the title screen");
        assert_eq!(new(&[3122, 6401], &[3122, 6401, 6402]), [2]);
        assert_eq!(new(&[3122, 6401], &[3122, 6401, 6402]), [], "only once");
        given.during_results(&ranks, &reached(&[MIND_ALPHA], true), |_| Some(false));
        let shown = given.without_results(&ranks, &Snapshot::of(&[3122]), &Snapshot::of(&[3122, 6401]));
        assert_eq!(shown, [], "the results screen showed it");
    }
}
