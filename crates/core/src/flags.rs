//! Event flags.
//!
//! The flag manager groups flags into fixed-size blocks and keeps the blocks in a
//! red-black tree (an MSVC `std::map`) keyed by `flag / flags_per_group`. Within a
//! block, flags are stored most significant bit first.
//!
//! The flags that the mod uses are all named here. Only those of a mission's own range are in [`mission`](crate::mission).

use crate::memory::{Memory, u32_at, u64_at};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::ops::{Range, RangeInclusive};

/// The menu for missions is open, from the first visit to the garage. Stays on.
const MISSION_MENU: u32 = 3122;
/// The same for Assembly.
pub const ASSEMBLY: u32 = 3123;
/// The game never turns this one on. Those around it belong to menus.
pub const NEVER: u32 = 3198;
/// The garage turns these on when the player comes back from the mission.
pub const ILLEGAL_ENTRY_CLEARED: u32 = 3400;
pub const ICE_WORM_CLEARED: u32 = 3430;
/// Destroy the Ice Worm is the next mission. The garage turns it on in every playthrough.
pub const ICE_WORM_NEXT: u32 = 3466;
/// Chests, and more. Each comes on for good when it is emptied. Others are in the range of a mission.
pub const CHESTS: Range<u32> = 4000..5000;
/// The player is in the garage. Still on while a sortie loads.
const IN_GARAGE: u32 = 5011;
/// Counts as a win in every mission. The garage turns it off.
pub const WIN: u32 = 5051;
const SORTIE_LOADING: u32 = 5084;
pub const ENDINGS_SEEN: RangeInclusive<u32> = 6000..=6002;
pub const ARENA_RANKS_CLEARED: RangeInclusive<u32> = 6050..=6056;
/// The garage turns these two kinds on when the player first comes back with the rank, or after beating the opponent.
pub const LOGHUNT_RANKS: RangeInclusive<u32> = 6401..=6415;
/// For the opponents that give a part.
pub const ARENA_REWARDS: RangeInclusive<u32> = 6447..=6451;
/// From here on, each mission has a range of its own.
pub const MISSIONS: u32 = 2_100_000_000;

const FLAGS_PER_GROUP: u64 = 0x1C;
const BLOCK_SIZE: u64 = 0x20;
const BLOCKS: u64 = 0x28;
const TREE_HEAD: u64 = 0x38;

const MAX_GROUPS: usize = 100_000;

/// The state of every flag group below a limit, at one moment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    flags_per_group: u32,
    groups: BTreeMap<u32, Vec<u8>>,
}

impl Snapshot {
    /// Reads flags below `max_flag`. `None` means the manager is not ready, or that it
    /// changed while being read.
    pub fn read(mem: &impl Memory, manager: u64, max_flag: u32) -> Option<Self> {
        let per_group = u32::try_from(mem.i32(manager + FLAGS_PER_GROUP)?).ok()?;
        if !(8..=1_000_000).contains(&per_group) {
            return None;
        }
        let block_size = u64::try_from(mem.i32(manager + BLOCK_SIZE)?).ok()?;
        let blocks = mem.u64(manager + BLOCKS)?;
        let head = mem.ptr(manager + TREE_HEAD)?;

        let mut groups = BTreeMap::new();
        let mut pending = vec![mem.ptr(head + 8)?];
        let mut visited = 0;
        while let Some(node) = pending.pop() {
            visited += 1;
            if visited > MAX_GROUPS {
                return None;
            }
            let n = mem.bytes(node, 0x38)?;
            if n[0x19] != 0 {
                continue; // sentinel
            }
            let key = u32_at(&n, 0x20)?;
            pending.push(u64_at(&n, 0x00)?);
            pending.push(u64_at(&n, 0x10)?);
            if u64::from(key) * u64::from(per_group) >= u64::from(max_flag) {
                continue;
            }
            let block = match u32_at(&n, 0x28)? {
                1 => blocks + block_size * u64::from(u32_at(&n, 0x30)?),
                3 => u64_at(&n, 0x30)?,
                _ => continue,
            };
            if block != 0 {
                groups.insert(key, mem.bytes(block, per_group.div_ceil(8) as usize)?);
            }
        }
        Some(Self {
            flags_per_group: per_group,
            groups,
        })
    }

    pub fn flags_per_group(&self) -> u32 {
        self.flags_per_group
    }

    pub fn group_count(&self) -> usize {
        self.groups.len()
    }

    pub fn is_set(&self, flag: u32) -> bool {
        let Some(group) = flag.checked_div(self.flags_per_group) else {
            return false;
        };
        let index = flag % self.flags_per_group;
        self.groups
            .get(&group)
            .and_then(|b| b.get(index as usize / 8))
            .is_some_and(|b| b & (0x80 >> (index % 8)) != 0)
    }

    /// Whether a save is loaded that has been to the garage. Loading one turns on all of its flags together.
    pub fn in_a_save(&self) -> bool {
        self.is_set(MISSION_MENU)
    }

    /// Whether the player is in the garage and stays there.
    pub fn in_garage(&self) -> bool {
        self.is_set(IN_GARAGE) && !self.is_set(SORTIE_LOADING)
    }

    pub fn set_flags(&self) -> Vec<u32> {
        self.changes_since(&Self {
            flags_per_group: self.flags_per_group,
            ..Self::default()
        })
        .into_iter()
        .map(|(flag, _)| flag)
        .collect()
    }

    /// Flags whose value differs from `old`, with their new value, in ascending order.
    /// Flags in groups missing from either side count as off there.
    pub fn changes_since(&self, old: &Self) -> Vec<(u32, bool)> {
        let empty = Vec::new();
        let mut out = Vec::new();
        let keys: std::collections::BTreeSet<_> = self.groups.keys().chain(old.groups.keys()).collect();
        for &key in keys {
            let new_block = self.groups.get(&key).unwrap_or(&empty);
            let old_block = old.groups.get(&key).unwrap_or(&empty);
            for i in 0..new_block.len().max(old_block.len()) {
                let now = new_block.get(i).copied().unwrap_or(0);
                let diff = now ^ old_block.get(i).copied().unwrap_or(0);
                for bit in 0..8 {
                    let index = i as u32 * 8 + bit;
                    let mask = 0x80 >> bit;
                    if diff & mask != 0 && index < self.flags_per_group {
                        out.push((key * self.flags_per_group + index, now & mask != 0));
                    }
                }
            }
        }
        out
    }
}

/// Address and bit mask of one flag, if its group is loaded.
pub fn locate(mem: &impl Memory, manager: u64, flag: u32) -> Option<(u64, u8)> {
    let per_group = u32::try_from(mem.i32(manager + FLAGS_PER_GROUP)?)
        .ok()
        .filter(|n| *n > 0)?;
    let (group, index) = (flag / per_group, flag % per_group);
    let mut node = mem.ptr(mem.ptr(manager + TREE_HEAD)? + 8)?;
    for _ in 0..64 {
        let n = mem.bytes(node, 0x38)?;
        if n[0x19] != 0 {
            return None;
        }
        let block = match (group.cmp(&u32_at(&n, 0x20)?), u32_at(&n, 0x28)?) {
            (Ordering::Less, _) => {
                node = u64_at(&n, 0x00)?;
                continue;
            }
            (Ordering::Greater, _) => {
                node = u64_at(&n, 0x10)?;
                continue;
            }
            (Ordering::Equal, 1) => {
                let size = u64::try_from(mem.i32(manager + BLOCK_SIZE)?).ok()?;
                mem.ptr(manager + BLOCKS)? + size * u64::from(u32_at(&n, 0x30)?)
            }
            (Ordering::Equal, 3) => u64_at(&n, 0x30).filter(|b| *b != 0)?,
            _ => return None,
        };
        return Some((block + u64::from(index / 8), 0x80 >> (index % 8)));
    }
    None
}

/// What a flag is believed to mean, for readable logs.
#[cfg(feature = "diagnostics")]
pub fn label(flag: u32) -> Option<&'static str> {
    let known = LABELS.binary_search_by_key(&flag, |l| l.0).ok().map(|i| LABELS[i].1);
    known.or_else(|| crate::mission::label(flag))
}

/// Story and rank flags come from the Archipelago mod's in-game scans; 31xx from
/// `UnlockParam_MenuCommand`.
#[cfg(feature = "diagnostics")]
#[rustfmt::skip]
const LABELS: &[(u32, &str)] = &[
    (3122, "menu unlock: Mission"), (3123, "menu unlock: Assemble"), (3124, "menu unlock: Paint"),
    (3125, "menu unlock: Design"), (3126, "menu unlock: AC Test"), (3127, "menu unlock: Market"),
    (3130, "menu unlock: Online Arena unban"), (3131, "menu unlock: OS Update"),
    (3133, "menu unlock: Online Arena"), (3134, "menu unlock: Replay Mission"), (3136, "menu unlock: Loghunt"),
    (3400, "clear: Illegal Entry"), (3401, "clear: Destroy Artillery Installations"),
    (3402, "clear: Grid 135 Cleanup"), (3403, "clear: Destroy the Transport Helicopters"),
    (3404, "clear: Destroy the Tester AC"), (3406, "clear: Attack the Dam Complex"),
    (3407, "clear: Weaponized Mining Ship"), (3409, "first garage visit"), (3410, "clear: Attack the Watchpoint"),
    (3411, "clear: Infiltrate Grid 086"), (3412, "clear: Doser Faction/Secret Data Breach"),
    (3420, "clear: Ocean Crossing"), (3421, "clear: Steal the Survey Data"),
    (3422, "clear: Attack the Refueling Base"), (3423, "clear: Eliminate V.VII"),
    (3424, "clear: Survey the Floating City"), (3427, "clear: Tunnel Sabotage/Corporate Salvage"),
    (3428, "clear: Heavy Missile Launch Support"), (3429, "clear: Attack the Old Spaceport"),
    (3430, "clear: Destroy the Ice Worm"), (3431, "clear: Underground Exploration Depth 1"),
    (3432, "clear: Underground Exploration Depth 2"), (3433, "clear: Underground Exploration Depth 3"),
    (3434, "clear: Ambush the Vespers/Redguns/V.III"), (3435, "clear: Unknown Territory Survey"),
    (3436, "clear: Reach the Coral Convergence"), (3437, "clear: MIA"),
    (3440, "clear: Escape/Regain Control of the Xylem"), (3441, "clear: Take the Floating City"),
    (3442, "clear: Corporate Forces/Cinder Carla"), (3443, "clear: Karman Line/Drive Block/Coral Release"),
    (3447, "clear: Closure Satellites/Bring Down the Xylem"), (3450, "clear: Operation Wallclimber"),
    (3451, "clear: Retrieve Combat Logs/Prisoner Rescue"), (3452, "clear: BAWS Arsenal No. 2/Mandatory Inspection"),
    (3461, "clear: Enforcement Squads/Special Forces Craft"), (3462, "clear: Eliminate Honest Brute"),
    (3463, "clear: Defend the Old Spaceport/Dam Complex"), (3464, "clear: Historic Data Recovery/Coral Export Denial"),
    (3466, "next: Destroy the Ice Worm"),
    (5001, "garage: choosing a mission?"), (5003, "garage: sortie confirmed?"), (5011, "in garage"),
    (5074, "mission won"), (5084, "sortie loading"),
    (6000, "ending A"), (6001, "ending B"), (6002, "ending C"),
    (6050, "arena F cleared"), (6051, "arena E cleared"), (6052, "arena D cleared"), (6053, "arena C cleared"),
    (6054, "arena B cleared"), (6055, "arena A cleared"), (6056, "arena S cleared"),
    (6105, "mission: played again?"),
    (6401, "Loghunt rank 1"), (6402, "Loghunt rank 2"), (6403, "Loghunt rank 3"), (6404, "Loghunt rank 4"),
    (6405, "Loghunt rank 5"), (6406, "Loghunt rank 6"), (6407, "Loghunt rank 7"), (6408, "Loghunt rank 8"),
    (6409, "Loghunt rank 9"), (6410, "Loghunt rank 10"), (6411, "Loghunt rank 11"), (6412, "Loghunt rank 12"),
    (6413, "Loghunt rank 13"), (6414, "Loghunt rank 14"), (6415, "Loghunt rank 15"),
];

#[cfg(test)]
impl Snapshot {
    /// A snapshot with just these flags on.
    pub(crate) fn of(flags: &[u32]) -> Self {
        let mut groups = BTreeMap::new();
        for f in flags {
            let block = groups.entry(f / 1000).or_insert_with(|| vec![0u8; 125]);
            block[(f % 1000 / 8) as usize] |= 0x80 >> (f % 1000 % 8);
        }
        Self {
            flags_per_group: 1000,
            groups,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::{BASE, FakeMemory};

    /// Manager at 0; head node at 0x100; root (group 3, indexed block 2) at 0x200;
    /// left child (group 0, direct block) at 0x300; right child (group 500) at 0x400.
    fn manager() -> FakeMemory {
        let mut m = FakeMemory::new(0x2000);
        m.put_i32(0x1C, 1000);
        m.put_i32(0x20, 125);
        m.put_ptr(0x28, 0x1000);
        m.put_ptr(0x38, 0x100);
        m.put(0x119, &[1]);
        m.put_ptr(0x108, 0x200);
        for (node, key, kind) in [(0x200, 3, 1), (0x300, 0, 3), (0x400, 500, 1)] {
            m.put_ptr(node, 0x100);
            m.put_ptr(node + 0x10, 0x100);
            m.put_i32(node + 0x20, key);
            m.put_i32(node + 0x28, kind);
        }
        m.put_ptr(0x200, 0x300);
        m.put_ptr(0x210, 0x400);
        m.put_i32(0x230, 2);
        m.put_ptr(0x330, 0x1800);
        m
    }

    const BLOCK_3000: usize = 0x1000 + 2 * 125;

    #[test]
    fn reads_indexed_and_direct_blocks() {
        let mut m = manager();
        m.put(BLOCK_3000 + 400 / 8, &[0b1000_0000]); // 3400
        m.put(0x1800, &[0b0000_0001]); // 7
        let s = Snapshot::read(&m, BASE, 100_000).unwrap();
        assert_eq!(s.set_flags(), [7, 3400]);
        assert_eq!(s.group_count(), 2, "group 500 is above the limit");
    }

    #[test]
    fn reports_changes_both_ways() {
        let mut m = manager();
        m.put(BLOCK_3000 + 400 / 8, &[0b1000_0000]);
        let before = Snapshot::read(&m, BASE, 100_000).unwrap();
        m.put(BLOCK_3000 + 400 / 8, &[0b0100_0000]);
        let after = Snapshot::read(&m, BASE, 100_000).unwrap();
        assert_eq!(after.changes_since(&before), [(3400, false), (3401, true)]);
        assert!(after.changes_since(&after).is_empty());
    }

    #[test]
    fn unready_or_corrupt_manager_is_none() {
        assert!(Snapshot::read(&FakeMemory::new(0x100), BASE, 100_000).is_none());
        assert!(Snapshot::read(&manager(), 0, 100_000).is_none());
        let mut cyclic = manager();
        cyclic.put_ptr(0x300, 0x200);
        assert!(Snapshot::read(&cyclic, BASE, 100_000).is_none());
    }

    #[test]
    fn locates_single_flags() {
        let mut m = manager();
        m.put(BLOCK_3000 + 400 / 8, &[0b0100_0000]); // 3401
        let s = Snapshot::read(&m, BASE, 100_000).unwrap();
        assert!(s.is_set(3401) && !s.is_set(3400) && !s.is_set(9999));
        assert_eq!(locate(&m, BASE, 3401), Some((BASE + BLOCK_3000 as u64 + 50, 0x40)));
        assert_eq!(locate(&m, BASE, 7), Some((BASE + 0x1800, 0x01)));
        assert_eq!(locate(&m, BASE, 4000), None);
        assert_eq!(locate(&FakeMemory::new(0x100), BASE, 7), None);
    }

    #[cfg(feature = "diagnostics")]
    #[test]
    fn labels_are_sorted() {
        assert!(LABELS.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(label(3127), Some("menu unlock: Market"));
    }
}
