//! Copies the machine code of functions, to be read offline.

use crate::extent::bounds;
use crate::module::GameModule;
use crate::process::Process;
use ac6rl_core::memory::Memory;
use std::collections::{BTreeSet, VecDeque};

const MAX_BYTES: usize = 0x100_0000;
/// Functions to follow from one, at most.
const MAX_TREE: usize = 1500;
/// Functions of a class to save, at most: of one that code refers to, and of one asked for.
const MAX_METHODS: u64 = 24;
const ALL_METHODS: u64 = 80;
/// How much to save of code that belongs to no function.
const FRAGMENT: usize = 0x200;

/// Hands out each function once.
#[derive(Debug, Default)]
pub struct Capture {
    seen: BTreeSet<u64>,
    total: usize,
}

impl Capture {
    /// Start and code of the function that contains `addr`, unless it was returned before.
    pub fn function(&mut self, module: &GameModule, addr: u64) -> Option<(u64, Vec<u8>)> {
        let start = start_of(module, addr).filter(|s| module.is_code(*s))?;
        if self.total >= MAX_BYTES || !self.seen.insert(start) {
            return None;
        }
        let code = read(module, start)?;
        self.total += code.len();
        Some((start, code))
    }

    /// The function at `root`, and those it calls, up to `depth` levels down. Counts the functions
    /// of the classes it creates as called.
    pub fn tree(&mut self, module: &GameModule, root: u64, depth: u32) -> Vec<(u64, Vec<u8>)> {
        let mut out = Vec::new();
        // Breadth first, so that hitting the limit drops the deepest functions.
        let mut queue = VecDeque::from([(root, 0)]);
        // Goes on from functions that were returned before, as what they call may not have been.
        let mut followed = BTreeSet::new();
        while let Some((addr, level)) = queue.pop_front() {
            let Some(start) = start_of(module, addr) else {
                continue;
            };
            if followed.len() >= MAX_TREE || !followed.insert(start) {
                continue;
            }
            let new = self.function(module, start);
            if level < depth {
                let code = new.as_ref().map(|(_, code)| code.clone());
                let Some(code) = code.or_else(|| read(module, start)) else {
                    continue;
                };
                queue.extend(callees(module, start, &code).map(|c| (c, level + 1)));
                queue.extend(methods(module, start, &code).map(|c| (c, level + 1)));
            }
            if let Some((start, code)) = new {
                out.extend(self.moved_start(module, start, &code));
                out.push((start, code));
            }
        }
        out
    }

    /// The functions in this class table, and those they call, up to `depth` levels down.
    pub fn class(&mut self, module: &GameModule, table: u64, depth: u32) -> Vec<(u64, Vec<u8>)> {
        let methods: Vec<_> = table_entries(module, table, ALL_METHODS).collect();
        methods.into_iter().flat_map(|m| self.tree(module, m, depth)).collect()
    }

    /// Where a function continues if it starts with a jump, which the game's copy protection
    /// does to some.
    fn moved_start(&mut self, module: &GameModule, start: u64, code: &[u8]) -> Option<(u64, Vec<u8>)> {
        let to = jump_target(start, code.first_chunk()?).filter(|_| code[0] == 0xE9)?;
        if !module.is_code(to) || self.total >= MAX_BYTES || !self.seen.insert(to) {
            return None;
        }
        self.total += FRAGMENT;
        Some((to, Process.bytes(to, FRAGMENT)?))
    }
}

/// Start of the function around this address. Code without an entry in the unwind table counts as starting there: the
/// smallest functions have none, and neither do the pieces that the copy protection moved.
fn start_of(module: &GameModule, addr: u64) -> Option<u64> {
    let known = bounds(module, addr).map(|b| b.start);
    known.or(module.is_code(addr).then_some(addr))
}

/// The code of the function that starts here.
fn read(module: &GameModule, start: u64) -> Option<Vec<u8>> {
    let size = match bounds(module, start).filter(|r| module.is_code(r.start)) {
        Some(range) => (range.end - range.start) as usize,
        None => FRAGMENT,
    };
    Process.bytes(start, size)
}

/// Destinations of `call rel32` (E8) and `jmp rel32` (E9). Other bytes can look like these, so a destination counts
/// only if a function starts there, or if it looks like one of those that the unwind table leaves out.
fn callees<'a>(module: &'a GameModule, start: u64, code: &'a [u8]) -> impl Iterator<Item = u64> + 'a {
    code.windows(5).enumerate().filter_map(move |(i, w)| {
        if !matches!(w[0], 0xE8 | 0xE9) {
            return None;
        }
        let to = jump_target(start + i as u64, w.first_chunk()?)?;
        let starts = module.is_code(to)
            && match bounds(module, to) {
                Some(b) => b.start == to,
                // After a return or padding, or a jump to a moved piece.
                None => w[0] == 0xE9 || matches!(Process.u8(to - 1), Some(0xC3 | 0xCC)),
            };
        starts.then_some(to)
    })
}

/// Destination of the jump or call of five bytes at `at`.
fn jump_target(at: u64, w: &[u8; 5]) -> Option<u64> {
    (at + 5).checked_add_signed(i32::from_le_bytes([w[1], w[2], w[3], w[4]]).into())
}

/// Functions in the tables that this code refers to with `lea reg, [rip + offset]`.
fn methods<'a>(module: &'a GameModule, start: u64, code: &'a [u8]) -> impl Iterator<Item = u64> + 'a {
    let tables = code.windows(7).enumerate().filter_map(move |(i, w)| {
        if !matches!(w[0], 0x48 | 0x4C) || w[1] != 0x8D || w[2] & 0xC7 != 5 {
            return None;
        }
        jump_target(start + i as u64 + 2, w[2..].first_chunk()?).filter(|t| module.contains(*t) && !module.is_code(*t))
    });
    tables.flat_map(move |table| table_entries(module, table, MAX_METHODS))
}

fn table_entries(module: &GameModule, table: u64, most: u64) -> impl Iterator<Item = u64> + '_ {
    (0..most)
        .map_while(move |i| Process.u64(table + 8 * i))
        .take_while(|f| module.is_code(*f))
        .filter(|f| bounds(module, *f).is_some_and(|b| b.start == *f))
}
