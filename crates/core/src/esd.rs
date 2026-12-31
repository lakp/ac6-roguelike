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

/// Where a mission waits for a part of its own that follows a win: a group and a state, the same
/// in all missions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// Before the win counts: closing scenes and messages.
    Ending,
    /// After that, before the success screen.
    Debriefing,
    BeforeResults,
}

impl Wait {
    const fn place(self) -> (u64, u64) {
        match self {
            Self::Ending => (0x7FFF_FFFE, 10),
            Self::Debriefing => (0x7FFF_FFF4, 3),
            Self::BeforeResults => (0x7FFF_FFF9, 38),
        }
    }
}

/// Sizes, and where they have the table of states, and that of pointers to conditions.
const GROUP: u64 = 0x20;
const STATE: u64 = 0x48;
const STATES: u64 = 0x08;
const STATE_COUNT: u64 = 0x10;
const CONDITIONS: u64 = 0x08;
const CONDITION_COUNT: u64 = 0x10;
/// In a condition: those to check once it is true, and the pointer and length of its formula.
const THEN: u64 = 0x18;
const FORMULA: u64 = 0x28;
/// The formulas "the machine called here has ended", and "1", which is always true.
const HAS_ENDED: [u8; 4] = [0xB9, 0xBA, 0x96, 0xA1];
const ALWAYS: [u8; 2] = [0x41, 0xA1];

/// The changes that make a mission go on without waiting: where, and what to write there. Empty if
/// the machine is not built as expected.
pub fn skip(mem: &impl Memory, machine: &Machine, wait: Wait) -> Vec<(u64, [u8; 16])> {
    changes(mem, machine, wait).unwrap_or_default()
}

fn changes(mem: &impl Memory, machine: &Machine, wait: Wait) -> Option<Vec<(u64, [u8; 16])>> {
    const MOST: i32 = 0x400;
    let count = |at: u64| mem.i32(at).filter(|n| (1..=MOST).contains(n)).map(|n| n as u64);
    let find = |table: u64, rows: u64, size: u64, id: u64| {
        let (rows, table) = (count(rows)?, mem.ptr(table)?);
        (0..rows).map(|i| table + size * i).find(|at| mem.u64(*at) == Some(id))
    };
    let head = machine.address;
    let (group, state) = wait.place();
    let group = find(head + GROUPS as u64, head + GROUP_COUNT as u64, GROUP, group)?;
    let state = find(group + STATES, group + STATE_COUNT, STATE, state)?;
    let table = mem.ptr(state + CONDITIONS)?;
    let conditions: Option<Vec<_>> = (0..count(state + CONDITION_COUNT)?)
        .map(|i| mem.ptr(table + 8 * i))
        .collect();
    let conditions = conditions?;
    let is = |condition: u64, formula: &[u8]| {
        let text = mem.ptr(condition + FORMULA).and_then(|f| mem.bytes(f, formula.len()));
        text.as_deref() == Some(formula) && mem.u64(condition + FORMULA + 8) == Some(formula.len() as u64)
    };
    // The last one leads on in any case.
    let last = mem.ptr(mem.ptr(conditions.last()? + THEN)?)?;
    let expected = conditions.iter().all(|c| is(*c, &HAS_ENDED)) && is(last, &ALWAYS);
    let always = expected.then(|| mem.bytes(last + FORMULA, 16))??.try_into().ok()?;
    Some(conditions.iter().map(|c| (c + FORMULA, always)).collect())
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
    fn finds_what_a_mission_waits_for() {
        let mut m = FakeMemory::new(0x1000);
        let machine = Machine {
            name: "t010460000".into(),
            address: BASE,
            size: 0x1000,
        };
        let (group, state) = Wait::BeforeResults.place();
        m.put_ptr(GROUPS, 0x100);
        m.put_i32(GROUP_COUNT, 2);
        m.put(0x120, &group.to_le_bytes());
        m.put_ptr(0x128, 0x200);
        m.put_i32(0x130, 3);
        m.put_i32(0x290, state as i32); // third state
        m.put_ptr(0x298, 0x300);
        m.put_i32(0x2A0, 2);
        m.put_ptr(0x300, 0x400);
        m.put_ptr(0x308, 0x480);
        m.put_ptr(0x498, 0x500); // the second condition's own
        m.put_ptr(0x500, 0x600);
        for (condition, formula) in [(0x400, &HAS_ENDED[..]), (0x480, &HAS_ENDED), (0x600, &ALWAYS)] {
            m.put_ptr(condition + 0x28, condition + 0x40);
            m.put_i32(condition + 0x30, formula.len() as i32);
            m.put(condition + 0x40, formula);
        }
        let found = skip(&m, &machine, Wait::BeforeResults);
        let places: Vec<_> = found.iter().map(|c| c.0 - BASE).collect();
        assert_eq!(places, [0x428, 0x4A8]);
        assert!(found.iter().all(|c| c.1 == m.0[0x628..0x638]));
        assert!(skip(&m, &machine, Wait::Ending).is_empty(), "not in this machine");
        m.put(0x428, &found[0].1);
        assert!(skip(&m, &machine, Wait::BeforeResults).is_empty(), "done already");
    }

    #[test]
    fn a_loop_in_the_table_ends() {
        let mut m = repository();
        m.put_ptr(0x300 + NODE_NEXT as usize, 0x200);
        assert_eq!(machines(&m, BASE).len(), MAX_CHAIN);
    }
}
