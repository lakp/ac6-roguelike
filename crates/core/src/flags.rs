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
/// The garage turns it on when the player comes back from the mission.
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

const MAX_GROUPS: usize = 100_000;

/// The flag manager, as far as it takes to find the blocks.
struct Manager<'a, M> {
    mem: &'a M,
    flags_per_group: u32,
    block_size: u64,
    /// Address of the blocks that go by number.
    blocks: u64,
    /// The tree's first node.
    root: u64,
}

/// A group in the tree.
struct Node {
    group: u32,
    /// The nodes with the groups below and above this one.
    below: u64,
    above: u64,
    /// Address of the flags, if there are any.
    block: Option<u64>,
}

impl<'a, M: Memory> Manager<'a, M> {
    /// `None` if it is not ready.
    fn read(mem: &'a M, address: u64) -> Option<Self> {
        let flags_per_group = u32::try_from(mem.i32(address + 0x1C)?).ok()?;
        let head = mem.ptr(address + 0x38)?;
        (8..=1_000_000).contains(&flags_per_group).then_some(Self {
            mem,
            flags_per_group,
            block_size: u64::try_from(mem.i32(address + 0x20)?).ok()?,
            blocks: mem.u64(address + 0x28)?,
            root: mem.ptr(head + 8)?,
        })
    }

    /// The node at this address. The one that ends each branch has no group: that is `Some(None)`.
    fn node(&self, address: u64) -> Option<Option<Node>> {
        let n = self.mem.bytes(address, 0x38)?;
        if n[0x19] != 0 {
            return Some(None);
        }
        let block = match u32_at(&n, 0x28)? {
            1 => Some(self.blocks + self.block_size * u64::from(u32_at(&n, 0x30)?)),
            3 => u64_at(&n, 0x30).filter(|b| *b != 0),
            _ => None,
        };
        Some(Some(Node {
            group: u32_at(&n, 0x20)?,
            below: u64_at(&n, 0x00)?,
            above: u64_at(&n, 0x10)?,
            block,
        }))
    }
}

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
        let manager = Manager::read(mem, manager)?;
        let per_group = manager.flags_per_group;
        let mut groups = BTreeMap::new();
        let mut pending = vec![manager.root];
        let mut visited = 0;
        while let Some(address) = pending.pop() {
            visited += 1;
            if visited > MAX_GROUPS {
                return None;
            }
            let Some(node) = manager.node(address)? else { continue };
            pending.extend([node.below, node.above]);
            let wanted = u64::from(node.group) * u64::from(per_group) < u64::from(max_flag);
            if let Some(block) = node.block.filter(|_| wanted) {
                groups.insert(node.group, mem.bytes(block, per_group.div_ceil(8) as usize)?);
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
    /// More than a balanced tree can have.
    const MAX_DEPTH: usize = 64;
    let manager = Manager::read(mem, manager)?;
    let (group, index) = (flag / manager.flags_per_group, flag % manager.flags_per_group);
    let mut address = manager.root;
    for _ in 0..MAX_DEPTH {
        let node = manager.node(address)??;
        address = match group.cmp(&node.group) {
            Ordering::Less => node.below,
            Ordering::Greater => node.above,
            Ordering::Equal => return Some((node.block? + u64::from(index / 8), 0x80 >> (index % 8))),
        };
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

/// Flags for tests.
#[cfg(any(test, feature = "fakes"))]
pub mod fake {
    use super::Snapshot;
    use std::collections::{BTreeMap, BTreeSet};

    const PER_GROUP: u32 = 1000;
    const BLOCK: usize = 125;

    impl Snapshot {
        /// A snapshot with just these flags on.
        pub fn of(flags: &[u32]) -> Self {
            let mut groups = BTreeMap::new();
            for f in flags {
                turn_on(groups.entry(f / PER_GROUP).or_insert_with(|| vec![0; BLOCK]), *f);
            }
            Self {
                flags_per_group: PER_GROUP,
                groups,
            }
        }
    }

    fn turn_on(block: &mut [u8], flag: u32) {
        let index = flag % PER_GROUP;
        block[index as usize / 8] |= 0x80 >> (index % 8);
    }

    /// The memory of a flag manager that is at `base`, with the groups of these flags, all of which are on. From the
    /// second group on, every other one has a pointer to its block instead of the block's number.
    pub fn manager(base: u64, flags: &[u32]) -> Vec<u8> {
        const HEAD: usize = 0x40;
        const NODES: usize = 0x80;
        const NODE: usize = 0x40;
        let groups: BTreeSet<_> = flags.iter().map(|f| f / PER_GROUP).collect();
        let blocks = NODES + NODE * groups.len();
        let mut memory = vec![0; blocks + BLOCK * groups.len()];
        for flag in flags {
            let block = blocks + BLOCK * groups.range(..flag / PER_GROUP).count();
            turn_on(&mut memory[block..block + BLOCK], *flag);
        }

        let address = |offset: usize| base + offset as u64;
        let (count, root) = (groups.len(), groups.len() / 2);
        let node = |i: Option<usize>| match i.filter(|i| *i < count) {
            Some(i) => address(NODES + NODE * i),
            None => address(HEAD),
        };
        let mut put = |at: usize, value: u64| memory[at..at + 8].copy_from_slice(&value.to_le_bytes());
        put(0x18, u64::from(PER_GROUP) << 32);
        put(0x20, BLOCK as u64);
        put(0x28, address(blocks));
        put(0x38, address(HEAD));
        put(HEAD + 0x08, node(Some(root)));
        put(HEAD + 0x18, 1 << 8);
        for (i, group) in groups.iter().enumerate() {
            let (kind, block) = match i % 2 {
                0 => (1, i as u64),
                _ => (3, address(blocks + BLOCK * i)),
            };
            let at = NODES + NODE * i;
            put(at, node(i.checked_sub(1).filter(|_| i <= root)));
            put(at + 0x10, node((i >= root).then_some(i + 1)));
            put(at + 0x20, u64::from(*group));
            put(at + 0x28, kind);
            put(at + 0x30, block);
        }
        memory
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::{BASE, FakeMemory};

    fn with_flags(flags: &[u32]) -> FakeMemory {
        FakeMemory(fake::manager(BASE, flags))
    }

    #[test]
    fn reads_all_groups_below_a_limit() {
        let flags = [7, 3400, 3409, 5011, 6401, 2_101_405_403];
        let read = |limit| Snapshot::read(&with_flags(&flags), BASE, limit).unwrap();
        assert_eq!(read(u32::MAX), Snapshot::of(&flags));
        assert_eq!(read(6000).set_flags(), flags[..4]);
    }

    #[test]
    fn reports_changes_both_ways() {
        let (before, after) = (Snapshot::of(&[3400, 5011]), Snapshot::of(&[3401, 5011, 6401]));
        assert_eq!(
            after.changes_since(&before),
            [(3400, false), (3401, true), (6401, true)]
        );
        assert!(after.changes_since(&after).is_empty());
    }

    #[test]
    fn unready_or_corrupt_manager_is_none() {
        let read = |m: &FakeMemory, at| Snapshot::read(m, at, u32::MAX);
        assert_eq!(read(&FakeMemory::new(0x100), BASE), None);
        let mut m = with_flags(&[7]);
        assert_eq!(read(&m, 0), None);
        assert!(read(&m, BASE).is_some());
        let (head, node) = (0x38, 0x80);
        let root = m.ptr(m.ptr(BASE + head).unwrap() + 8).unwrap();
        assert_eq!(root, BASE + node);
        m.put_ptr(node as usize, node as usize);
        assert_eq!(read(&m, BASE), None, "it goes in circles");
        assert_eq!(locate(&m, BASE, 7).map(|l| l.1), Some(0x01), "found before that");
    }

    #[test]
    fn locates_single_flags() {
        let flags = [7, 3401, 5011, 6401, 9999];
        let mut m = with_flags(&flags);
        for flag in flags {
            let (address, mask) = locate(&m, BASE, flag).unwrap();
            let byte = m.u8(address).unwrap();
            assert_ne!(byte & mask, 0, "{flag}");
            m.put((address - BASE) as usize, &[byte & !mask]);
        }
        let left = Snapshot::read(&m, BASE, u32::MAX).unwrap();
        assert!(left.set_flags().is_empty());
        assert_eq!(left.group_count(), flags.len());
        assert!(!Snapshot::of(&flags).is_set(3400) && Snapshot::of(&flags).is_set(3401));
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
