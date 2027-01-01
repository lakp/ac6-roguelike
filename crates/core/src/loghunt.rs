//! Which Loghunt and arena rewards the player still has to get.
//!
//! The game goes by the inventory, where it never finds a part that was replaced. The save has a
//! flag for each Loghunt rank and for each arena opponent that gives a part. The garage turns it on
//! when the player first comes back with that rank, or after beating that opponent.

use crate::flags::Snapshot;
use crate::item::ItemId;
use crate::memory::Memory;
use crate::params::{Tables, Unlock};
use std::collections::{BTreeMap, BTreeSet};

const RANKS: u32 = 15;

/// Rows of `ArenaParam` for the opponents that give parts, in the order of their flags.
const OPPONENTS: [(u32, &str); 5] = [
    (128, "Freud"),
    (208, "NIGHTFALL"),
    (209, "STEEL HAZE ORTUS"),
    (210, "HAL 826"),
    (211, "Ayre"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reward {
    /// All parts of a Loghunt rank count as one reward.
    Rank(u32),
    /// All parts for beating an arena opponent do too.
    Arena(u32),
    /// A part that depends on neither.
    Part(ItemId),
}

impl Reward {
    /// The flag that comes on in the garage after this reward was due.
    fn flag(self) -> Option<u32> {
        match self {
            Self::Rank(rank) => Some(6400 + rank),
            Self::Arena(row) => (6447..).zip(OPPONENTS).find(|(_, o)| o.0 == row).map(|(flag, _)| flag),
            Self::Part(_) => None,
        }
    }
}

impl std::fmt::Display for Reward {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rank(rank) => write!(f, "Loghunt rank {rank}"),
            Self::Arena(row) => {
                let name = OPPONENTS.iter().find(|o| o.0 == *row).map_or("?", |o| o.1);
                write!(f, "arena opponent {row} {name}")
            }
            Self::Part(part) => write!(f, "{part}"),
        }
    }
}

/// The parts that Loghunt ranks and arena opponents give, by row ID. Those are unique among all
/// kinds of parts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sources(BTreeMap<u32, Reward>);

impl Sources {
    pub const fn none() -> Self {
        Self(BTreeMap::new())
    }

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
        /// Met once an arena opponent is beaten.
        const BEATEN: u32 = 3;
        /// Met from a certain rank on.
        const RANK: u32 = 4;
        // It is not known whether the game counts ranks from 0, but the first one has a reward.
        let ranks = conditions.iter().filter(|(_, c)| c.kind == RANK);
        let first = ranks.map(|(_, c)| c.reference).min().unwrap_or_default();
        let reward = |c: &Unlock| match c.kind {
            RANK => (c.reference - first < RANKS).then_some(Reward::Rank(c.reference - first + 1)),
            BEATEN => Some(Reward::Arena(c.reference)).filter(|r| r.flag().is_some()),
            _ => None,
        };
        let sources = conditions.iter().filter_map(|(part, c)| Some((*part, reward(c)?)));
        Self(sources.collect())
    }

    /// What the player gets this part for.
    pub fn of(&self, part: ItemId) -> Reward {
        self.0.get(&part.row()).copied().unwrap_or(Reward::Part(part))
    }

    /// What gives which part, in order.
    pub fn list(&self) -> Vec<(Reward, u32)> {
        let mut list: Vec<_> = self.0.iter().map(|(part, reward)| (*reward, *part)).collect();
        list.sort_unstable();
        list
    }

    /// Rewards whose flags came on between two moments of the same game.
    fn new_flags(&self, old: &Snapshot, now: &Snapshot) -> Vec<Reward> {
        if !old.is_set(MISSION_MENU) {
            return Vec::new();
        }
        let rewards: BTreeSet<_> = self.0.values().copied().collect();
        let new = |reward: &Reward| reward.flag().is_some_and(|f| now.is_set(f) && !old.is_set(f));
        rewards.into_iter().filter(new).collect()
    }
}

/// Loading a save turns this flag on together with all others. It then stays on.
pub(crate) const MISSION_MENU: u32 = 3122;

/// A part whose condition is met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reached {
    pub part: ItemId,
    /// Whether the game would give it, because the player does not own it.
    pub missing: bool,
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
        sources: &Sources,
        reached: &[Reached],
        is_set: impl Fn(u32) -> Option<bool>,
    ) -> Vec<(Reward, ItemId)> {
        let due = reached.iter().filter_map(|r| {
            let reward = sources.of(r.part);
            let due = reward.flag().and_then(&is_set).map_or(r.missing, |on| !on);
            (due && self.0.insert(reward)).then_some((reward, r.part))
        });
        due.collect()
    }

    /// The rewards that were due without a results screen. Counts them as given.
    pub fn without_results(&mut self, sources: &Sources, old: &Snapshot, now: &Snapshot) -> Vec<Reward> {
        let new = sources.new_flags(old, now).into_iter();
        new.filter(|reward| self.0.insert(*reward)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::{BASE, FakeMemory};

    const MIND_ALPHA: ItemId = ItemId(0x131A_3850);
    const JVLN_RIGHT: ItemId = ItemId(10_170_000);
    const JVLN_LEFT: ItemId = ItemId(15_170_000);
    const REDSHIFT_RIGHT: ItemId = ItemId(10_150_300);
    const REDSHIFT_LEFT: ItemId = ItemId(20_000_300);
    const OTHER: ItemId = ItemId(10_110_200);

    fn sources(first: u32) -> Sources {
        let unlock = |kind, reference| Unlock { kind, reference };
        Sources::new(&[
            (MIND_ALPHA.row(), unlock(4, first)),
            (JVLN_RIGHT.row(), unlock(4, first + 1)),
            (JVLN_LEFT.row(), unlock(4, first + 1)),
            (REDSHIFT_RIGHT.row(), unlock(3, 211)),
            (REDSHIFT_LEFT.row(), unlock(3, 211)),
            (OTHER.row(), unlock(2, 0)),
            (98, unlock(3, 100)),
            (99, unlock(4, first + 15)),
        ])
    }

    fn reached(parts: &[ItemId], missing: bool) -> Vec<Reached> {
        parts.iter().map(|part| Reached { part: *part, missing }).collect()
    }

    #[test]
    fn numbers_ranks_from_one() {
        for first in [0, 1] {
            let s = sources(first);
            let of = [MIND_ALPHA, JVLN_RIGHT, JVLN_LEFT, REDSHIFT_LEFT].map(|p| s.of(p));
            let expected = [Reward::Rank(1), Reward::Rank(2), Reward::Rank(2), Reward::Arena(211)];
            assert_eq!(of, expected);
            for part in [OTHER, ItemId(98), ItemId(99)] {
                assert_eq!(s.of(part), Reward::Part(part), "not a rank or opponent with a flag");
            }
        }
        assert_eq!(Sources::new(&[]), Sources::default());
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
        let conditions = Sources::conditions(&m, &Tables::read(&m, BASE).unwrap()).unwrap();
        let rank = Unlock { kind: 4, reference: 1 };
        assert_eq!(conditions, [(MIND_ALPHA.row(), rank)]);
        assert_eq!(Sources::new(&conditions).list(), [(Reward::Rank(1), MIND_ALPHA.row())]);
    }

    #[test]
    fn a_rank_gives_one_reward_until_its_flag_is_on() {
        let (sources, mut given) = (sources(1), Given::new());
        let all = reached(&[MIND_ALPHA, JVLN_RIGHT, JVLN_LEFT], true);
        let mut due = |reached: &[Reached], on: &[u32]| {
            let due = given.during_results(&sources, reached, |f| Some(on.contains(&f)));
            due.into_iter().map(|d| d.0).collect::<Vec<_>>()
        };
        assert_eq!(due(&all[..1], &[]), [Reward::Rank(1)]);
        assert_eq!(due(&all[..1], &[]), [], "two missions in a row, no garage in between");
        assert_eq!(due(&all, &[6401]), [Reward::Rank(2)], "right and left are one reward");
        assert_eq!(due(&all, &[6401, 6402]), []);
        given.forget();
        let after_restart = given.during_results(&sources, &all, |f| Some(f <= 6402));
        assert_eq!(after_restart, []);
    }

    #[test]
    fn owning_the_part_does_not_cost_the_reward() {
        let due = |flag| Given::new().during_results(&sources(1), &reached(&[MIND_ALPHA], false), |_| flag);
        assert_eq!(due(Some(false)), [(Reward::Rank(1), MIND_ALPHA)]);
        assert_eq!(due(None), [], "without the flag, the inventory decides");
    }

    #[test]
    fn other_parts_go_by_the_inventory() {
        let mut given = Given::new();
        let mut due = |missing| given.during_results(&sources(1), &reached(&[OTHER], missing), |_| Some(false));
        assert_eq!(due(false), []);
        assert_eq!(due(true), [(Reward::Part(OTHER), OTHER)]);
        assert_eq!(due(true), []);
    }

    #[test]
    fn ranks_without_results_are_noticed_in_the_garage() {
        let (sources, mut given) = (sources(1), Given::new());
        let mut new =
            |old: &[u32], now: &[u32]| given.without_results(&sources, &Snapshot::of(old), &Snapshot::of(now));
        assert_eq!(new(&[], &[3122, 6401]), [], "a save was loaded");
        assert_eq!(new(&[3122, 6401], &[]), [], "back to the title screen");
        assert_eq!(new(&[3122, 6401], &[3122, 6401, 6402]), [Reward::Rank(2)]);
        assert_eq!(new(&[3122, 6401], &[3122, 6401, 6402]), [], "only once");
        given.during_results(&sources, &reached(&[MIND_ALPHA], true), |_| Some(false));
        let shown = given.without_results(&sources, &Snapshot::of(&[3122]), &Snapshot::of(&[3122, 6401]));
        assert_eq!(shown, [], "the results screen showed it");
    }

    #[test]
    fn beating_an_opponent_gives_one_reward_until_its_flag_is_on() {
        let flags = OPPONENTS.map(|o| Reward::Arena(o.0).flag());
        assert_eq!(flags, [6447, 6448, 6449, 6450, 6451].map(Some));
        let (sources, mut given) = (sources(1), Given::new());
        let both = reached(&[REDSHIFT_RIGHT, REDSHIFT_LEFT], true);
        let due = given.during_results(&sources, &both, |_| Some(false));
        assert_eq!(due, [(Reward::Arena(211), REDSHIFT_RIGHT)], "both parts are one reward");
        let (old, now) = (Snapshot::of(&[3122]), Snapshot::of(&[3122, 6451]));
        assert_eq!(
            given.without_results(&sources, &old, &now),
            [],
            "the results screen showed it"
        );
        given.forget();
        assert_eq!(
            given.during_results(&sources, &both, |f| Some(f == 6451)),
            [],
            "after a restart"
        );
        assert_eq!(given.without_results(&sources, &old, &now), [Reward::Arena(211)]);
        assert_eq!(given.without_results(&sources, &now, &now), []);
    }
}
