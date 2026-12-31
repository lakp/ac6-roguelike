//! Finds the event scripts and state machines the game has loaded.

use crate::process::Process;
use ac6rl_core::memory::Memory;
use ac6rl_core::script::{self, HEADER_SIZE, SIGNATURES};
use memchr::memmem;
use std::ops::Range;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_READWRITE, VirtualQuery,
};
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};

const CHUNK: usize = 0x10_0000;
const UNFAMILIAR_BYTES: usize = 0x200;
/// Length of the longest signature.
const OVERLAP: usize = 8;

/// Calls `found` with the address and contents of each file, and returns how many bytes were
/// searched. Takes seconds, so run it on a thread of its own.
///
/// Leftovers of freed files can turn up too, and may be damaged.
pub fn search(mut found: impl FnMut(u64, Vec<u8>)) -> u64 {
    // SAFETY: only affects the calling thread.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    let finders = SIGNATURES.map(memmem::Finder::new);
    let mut buf = vec![0; CHUNK];
    let own = buf.as_ptr() as u64..buf.as_ptr() as u64 + CHUNK as u64;
    let mut searched = 0;
    for region in heap() {
        let mut at = region.start;
        while at < region.end {
            let part = &mut buf[..CHUNK.min((region.end - at) as usize)];
            if Process.read(at, part) {
                for hit in finders.iter().flat_map(|f| f.find_iter(part)) {
                    let addr = at + hit as u64;
                    if own.contains(&addr) {
                        continue;
                    }
                    let header = Process.bytes(addr, HEADER_SIZE).unwrap_or_default();
                    // An unfamiliar state machine is still worth a look.
                    let unfamiliar = header.starts_with(SIGNATURES[1]) || header.starts_with(SIGNATURES[2]);
                    let size = script::size(&header).or(unfamiliar.then_some(UNFAMILIAR_BYTES));
                    if let Some(bytes) = size.and_then(|s| Process.bytes(addr, s)) {
                        found(addr, bytes);
                    }
                }
            }
            searched += part.len() as u64;
            // Overlap, for a signature that straddles two chunks.
            let step = if part.len() == CHUNK {
                CHUNK - OVERLAP + 1
            } else {
                CHUNK
            };
            at += step as u64;
        }
    }
    searched
}

/// Makes events of the running mission end without waiting, as described at
/// [`script::without_waits`]. Returns the events that were changed.
///
/// # Safety
/// Changes what the game does next, in ways its scripts were not tested for.
pub unsafe fn remove_waits(pick: impl Fn(u32) -> bool) -> Vec<u32> {
    let mut edits = Vec::new();
    search(|addr, bytes| {
        let found = script::without_waits(&bytes, &pick);
        edits.extend(found.into_iter().map(|e| (addr + e.offset as u64, e)));
    });
    // Write only where the script still is.
    edits.retain(|(at, e)| {
        // SAFETY: replaces an instruction of a loaded script with another one from the same script.
        Process.bytes(*at, e.old.len()).is_some_and(|now| now == e.old) && unsafe { Process.write(*at, &e.new) }
    });
    edits.into_iter().map(|(_, e)| e.event).collect()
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
