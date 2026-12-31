//! Copies the machine code of functions, to be read offline.

use crate::module::GameModule;
use crate::process::Process;
use ac6rl_core::memory::Memory;
use std::collections::BTreeSet;
use std::ops::Range;
use windows_sys::Win32::System::Diagnostics::Debug::RtlLookupFunctionEntry;

const MAX_BYTES: usize = 0x4_0000;

/// Hands out each function once.
#[derive(Debug, Default)]
pub struct Capture {
    seen: BTreeSet<u64>,
    total: usize,
}

impl Capture {
    /// Start and code of the function that contains `addr`, unless it was returned before.
    pub fn function(&mut self, module: &GameModule, addr: u64) -> Option<(u64, Vec<u8>)> {
        let range = bounds(addr).filter(|r| module.is_code(r.start))?;
        if self.total >= MAX_BYTES || !self.seen.insert(range.start) {
            return None;
        }
        let code = Process.bytes(range.start, (range.end - range.start) as usize)?;
        self.total += code.len();
        Some((range.start, code))
    }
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
