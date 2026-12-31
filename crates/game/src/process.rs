//! Reads of our own address space that fail instead of faulting.

use ac6rl_core::memory::Memory;
use windows_sys::Win32::System::{Diagnostics::Debug::ReadProcessMemory, Threading::GetCurrentProcess};

/// This process. Game structures can be freed or moved while another thread reads
/// them, so reads go through the kernel, which reports bad addresses as errors.
#[derive(Clone, Copy, Debug)]
pub struct Process;

impl Memory for Process {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        let mut done = 0;
        // SAFETY: `buf` is valid for writes of its length; the kernel validates `addr`.
        let ok = unsafe {
            ReadProcessMemory(
                GetCurrentProcess(),
                addr as *const _,
                buf.as_mut_ptr().cast(),
                buf.len(),
                &mut done,
            )
        };
        ok != 0 && done == buf.len()
    }
}
