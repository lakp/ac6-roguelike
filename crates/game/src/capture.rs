//! Copies the machine code of a few functions, to be read offline.

use crate::module::GameModule;
use crate::process::Process;
use ac6rl_core::memory::Memory;
use std::collections::{BTreeMap, VecDeque};
use std::ops::Range;
use windows_sys::Win32::System::Diagnostics::Debug::RtlLookupFunctionEntry;

const MAX_BYTES: usize = 0x2_0000;
/// Functions that call nothing have no entry in the unwind table, so their size is unknown.
const LEAF_SIZE: u64 = 0x60;

/// Code by start address: `roots`, and what they call or jump to, up to `depth` levels down.
pub fn functions(module: &GameModule, roots: &[u64], depth: u32) -> BTreeMap<u64, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut total = 0;
    // Breadth first, so that hitting the limit drops the deepest functions.
    let mut queue: VecDeque<_> = roots.iter().map(|r| (*r, 0)).collect();
    while let Some((addr, level)) = queue.pop_front() {
        let range = bounds(addr).unwrap_or(addr..addr + LEAF_SIZE);
        if !module.is_code(addr) || out.contains_key(&range.start) {
            continue;
        }
        let Some(code) = Process.bytes(range.start, (range.end - range.start) as usize) else {
            continue;
        };
        total += code.len();
        if total > MAX_BYTES {
            break;
        }
        if level < depth {
            queue.extend(targets(module, range.start, &code).map(|t| (t, level + 1)));
        }
        out.insert(range.start, code);
    }
    out
}

/// Extent of the function, or part of one, that the unwind table lists for this address.
fn bounds(addr: u64) -> Option<Range<u64>> {
    let mut base = 0;
    // SAFETY: any address is allowed; the result points into the module's own table.
    unsafe {
        let entry = RtlLookupFunctionEntry(addr, &mut base, std::ptr::null_mut());
        let e = entry.as_ref()?;
        Some(base + u64::from(e.BeginAddress)..base + u64::from(e.EndAddress))
    }
}

/// Destinations of `call rel32` (E8) and `jmp rel32` (E9). Other bytes can look like these,
/// so a destination counts only if a function starts there.
fn targets<'a>(module: &'a GameModule, start: u64, code: &'a [u8]) -> impl Iterator<Item = u64> + 'a {
    code.windows(5).enumerate().filter_map(move |(i, w)| {
        if !matches!(w[0], 0xE8 | 0xE9) {
            return None;
        }
        let to = (start + i as u64 + 5).checked_add_signed(i32::from_le_bytes([w[1], w[2], w[3], w[4]]).into())?;
        (module.is_code(to) && bounds(to).is_none_or(|b| b.start == to)).then_some(to)
    })
}
