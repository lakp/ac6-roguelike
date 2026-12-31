//! The state machines ("ESD") that run missions: they start the events of a mission's script and
//! decide what follows when those end. The game keeps them in `EsdRepository`, by name, without
//! the header their files have.

use crate::memory::{Memory, u32_at, u64_at};

const BUCKET_COUNT: u64 = 0x94;
const BUCKETS: u64 = 0x98;
const MAX_BUCKETS: i32 = 0x1000;
const MAX_CHAIN: usize = 0x100;

const NODE_NAME: u64 = 0x18;
const NODE_NAME_LENGTH: u64 = 0x28;
const NODE_NEXT: u64 = 0x50;
const NODE_HOLDER: u64 = 0x78;
const HOLDER_MACHINE: u64 = 0x08;
/// Shorter names are stored differently, and none of the game's are.
const NAME_LENGTHS: std::ops::RangeInclusive<u64> = 8..=64;

const HEAD: usize = 0x38;
const GROUPS: usize = 0x18;
const GROUP_COUNT: usize = 0x20;
/// The machine's own name comes last.
const LAST: usize = 0x28;
const LAST_LENGTH: usize = 0x30;
const MAX_SIZE: u64 = 0x40_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    /// `t` and nine digits. For a mission, `t01` and then the digits of its map, `m01_XX_YY_ZZ`.
    pub name: String,
    pub address: u64,
    /// Pointers in here are absolute addresses.
    pub size: usize,
}

/// Every state machine that is loaded.
pub fn machines(mem: &impl Memory, repository: u64) -> Vec<Machine> {
    let mut out = Vec::new();
    let count = mem
        .i32(repository + BUCKET_COUNT)
        .filter(|n| (1..=MAX_BUCKETS).contains(n));
    let (Some(count), Some(buckets)) = (count, mem.ptr(repository + BUCKETS)) else {
        return out;
    };
    for bucket in 0..count as u64 {
        let mut next = mem.ptr(buckets + 8 * bucket);
        for _ in 0..MAX_CHAIN {
            let Some(node) = next else { break };
            out.extend(machine(mem, node));
            next = mem.ptr(node + NODE_NEXT);
        }
    }
    out
}

fn machine(mem: &impl Memory, node: u64) -> Option<Machine> {
    let length = mem.u64(node + NODE_NAME_LENGTH).filter(|n| NAME_LENGTHS.contains(n))?;
    let name = mem.bytes(mem.ptr(node + NODE_NAME)?, 2 * length as usize)?;
    let name: Vec<_> = name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let address = mem.ptr(mem.ptr(node + NODE_HOLDER)? + HOLDER_MACHINE)?;
    let head = mem.bytes(address, HEAD)?;
    let end = u64_at(&head, LAST)?.checked_add(u64_at(&head, LAST_LENGTH)?.checked_mul(2)?)?;
    let size = end.checked_sub(address)?;
    let plausible = u32_at(&head, 0)? == 1
        && u64_at(&head, GROUP_COUNT)? > 0
        && (address..end).contains(&u64_at(&head, GROUPS)?)
        && size <= MAX_SIZE;
    plausible.then(|| Machine {
        name: String::from_utf16_lossy(&name),
        address,
        size: size as usize,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::{BASE, FakeMemory};

    fn repository() -> FakeMemory {
        let mut m = FakeMemory::new(0x1000);
        m.put_i32(BUCKET_COUNT as usize, 2);
        m.put_ptr(BUCKETS as usize, 0x100);
        m.put_ptr(0x108, 0x200); // the first bucket is empty
        for (node, name, machine) in [(0x200, "t010260000", 0x600), (0x300, "t000000201", 0x700)] {
            let utf16: Vec<_> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            m.put(node + 0x80, &utf16);
            m.put_ptr(node + NODE_NAME as usize, node + 0x80);
            m.put_i32(node + NODE_NAME_LENGTH as usize, 10);
            m.put_ptr(node + NODE_HOLDER as usize, node + 0xC0);
            m.put_ptr(node + 0xC0 + HOLDER_MACHINE as usize, machine);
            m.put_i32(machine, 1);
            m.put_ptr(machine + GROUPS, machine + 0x48);
            m.put_i32(machine + GROUP_COUNT, 3);
            m.put_ptr(machine + LAST, machine + 0x80);
            m.put_i32(machine + LAST_LENGTH, 11);
        }
        m.put_ptr(0x200 + NODE_NEXT as usize, 0x300);
        m
    }

    #[test]
    fn lists_machines_by_name() {
        let found = machines(&repository(), BASE);
        let names: Vec<_> = found.iter().map(|m| (&m.name[..], m.address - BASE, m.size)).collect();
        assert_eq!(names, [("t010260000", 0x600, 0x96), ("t000000201", 0x700, 0x96)]);
    }

    #[test]
    fn skips_machines_that_make_no_sense() {
        let mut m = repository();
        m.put_i32(0x600, 7);
        m.put(0x700 + LAST, &0u64.to_le_bytes());
        assert!(machines(&m, BASE).is_empty());
        assert!(machines(&FakeMemory::new(0x1000), BASE).is_empty());
    }

    #[test]
    fn a_loop_in_the_table_ends() {
        let mut m = repository();
        m.put_ptr(0x300 + NODE_NEXT as usize, 0x200);
        assert_eq!(machines(&m, BASE).len(), MAX_CHAIN);
    }
}
