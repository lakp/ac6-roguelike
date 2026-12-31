//! Finds the event scripts the game has loaded.

use crate::process::Process;
use ac6rl_core::memory::Memory;
use ac6rl_core::script::{self, HEADER_SIZE, SIGNATURE};
use memchr::memmem;
use std::ops::Range;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_READWRITE, VirtualQuery,
};
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};

const CHUNK: usize = 0x10_0000;

/// Calls `found` with the address and contents of each script, and returns how many bytes were
/// searched. Takes seconds, so run it on a thread of its own.
///
/// Leftovers of freed scripts can turn up too, and may be damaged.
pub fn search(mut found: impl FnMut(u64, Vec<u8>)) -> u64 {
    // SAFETY: only affects the calling thread.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    let finder = memmem::Finder::new(SIGNATURE);
    let mut buf = vec![0; CHUNK];
    let own = buf.as_ptr() as u64..buf.as_ptr() as u64 + CHUNK as u64;
    let mut searched = 0;
    for region in heap() {
        let mut at = region.start;
        while at < region.end {
            let part = &mut buf[..CHUNK.min((region.end - at) as usize)];
            if Process.read(at, part) {
                for hit in finder.find_iter(part) {
                    let addr = at + hit as u64;
                    if own.contains(&addr) {
                        continue;
                    }
                    let header = Process.bytes(addr, HEADER_SIZE).unwrap_or_default();
                    if let Some(bytes) = script::size(&header).and_then(|s| Process.bytes(addr, s)) {
                        found(addr, bytes);
                    }
                }
            }
            searched += part.len() as u64;
            // Overlap, for a signature that straddles two chunks.
            let step = if part.len() == CHUNK {
                CHUNK - SIGNATURE.len() + 1
            } else {
                CHUNK
            };
            at += step as u64;
        }
    }
    searched
}

/// Ordinary read-write memory. Leaves out files, and memory shared with the graphics card,
/// which is slow to read.
fn heap() -> Vec<Range<u64>> {
    let mut out = Vec::new();
    let mut at = 0u64;
    loop {
        // SAFETY: all-zero is valid for this plain struct.
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: `info` is valid for writes of the size given; any address may be queried.
        let n = unsafe { VirtualQuery(at as *const _, &mut info, size_of_val(&info)) };
        let end = info.BaseAddress as u64 + info.RegionSize as u64;
        if n == 0 || end <= at {
            return out;
        }
        if info.State == MEM_COMMIT && info.Type == MEM_PRIVATE && info.Protect == PAGE_READWRITE {
            out.push(at..end);
        }
        at = end;
    }
}
