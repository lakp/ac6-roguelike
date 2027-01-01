//! Tells where a function of the game starts and ends.

use crate::module::GameModule;
use crate::process::Process;
use ac6rl_core::memory::Memory;
use std::ops::Range;
use windows_sys::Win32::System::Diagnostics::Debug::{IMAGE_RUNTIME_FUNCTION_ENTRY, RtlLookupFunctionEntry};

/// Extent of the function around this address, from the unwind table. The compiler can split a
/// function into several entries, of which all but the first refer back to the one before.
pub(crate) fn bounds(module: &GameModule, addr: u64) -> Option<Range<u64>> {
    const MAX_PARTS: usize = 64;
    let base = module.base;
    let mut first = lookup(addr)?;
    for _ in 0..MAX_PARTS {
        let Some(parent) = parent(base, &first) else { break };
        first = parent;
    }
    let mut last = lookup(base + u64::from(first.BeginAddress))?;
    for _ in 0..MAX_PARTS {
        match lookup(base + u64::from(last.EndAddress)) {
            Some(next) if next.BeginAddress == last.EndAddress && parent(base, &next).is_some() => last = next,
            _ => break,
        }
    }
    Some(base + u64::from(first.BeginAddress)..base + u64::from(last.EndAddress))
}

fn lookup(addr: u64) -> Option<IMAGE_RUNTIME_FUNCTION_ENTRY> {
    let mut base = 0;
    // SAFETY: any address is allowed; the result is null or points into a module's own table.
    unsafe {
        RtlLookupFunctionEntry(addr, &mut base, std::ptr::null_mut())
            .as_ref()
            .copied()
    }
}

/// The entry that a chained entry continues.
fn parent(base: u64, entry: &IMAGE_RUNTIME_FUNCTION_ENTRY) -> Option<IMAGE_RUNTIME_FUNCTION_ENTRY> {
    const CHAINED: u8 = 4;
    // SAFETY: both fields of the union are plain integers.
    let info = base + u64::from(unsafe { entry.Anonymous.UnwindData });
    if Process.u8(info)? >> 3 & CHAINED == 0 {
        return None;
    }
    let codes = u64::from(Process.u8(info + 2)?).next_multiple_of(2);
    lookup(base + u64::from(Process.i32(info + 4 + 2 * codes)? as u32))
}
