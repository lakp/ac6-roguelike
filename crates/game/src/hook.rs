//! Replaces functions of the game.

use crate::process::Process;
use ac6rl_core::memory::Memory;
use retour::RawDetour;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, PoisonError};
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// The first eight bytes of a replaced function.
struct Patch {
    address: u64,
    before: u64,
    after: u64,
}

static PATCHES: Mutex<Vec<Patch>> = Mutex::new(Vec::new());

/// Makes calls to the function at `address` go to `replacement`, for the life of the process.
/// `prepare` gets the address at which the original can still be called, before the first call.
///
/// # Safety
/// `address` must be the start of a function, and `replacement` that of one that can take its
/// place.
pub unsafe fn install(address: u64, replacement: *const (), prepare: impl FnOnce(*const ())) -> Result<(), String> {
    let before = Process.u64(address);
    // SAFETY: the caller vouches for both functions.
    let detour = unsafe { RawDetour::new(address as *const (), replacement) }.map_err(|e| e.to_string())?;
    prepare(std::ptr::from_ref(detour.trampoline()));
    // SAFETY: as above, and `replacement` has what it needs.
    unsafe { detour.enable() }.map_err(|e| e.to_string())?;
    std::mem::forget(detour);
    // Functions start at multiples of 16, so that these bytes can be written in one go.
    if let Some((before, after)) = before.zip(Process.u64(address))
        && address.is_multiple_of(8)
    {
        let patch = Patch { address, before, after };
        PATCHES.lock().unwrap_or_else(PoisonError::into_inner).push(patch);
    }
    Ok(())
}

/// Replaces the functions again that the game has put back, and returns their addresses.
///
/// It was seen to do so minutes after the start. Functions that hold anything but their original
/// code are left alone.
pub fn repair() -> Vec<u64> {
    let patches = PATCHES.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: `install` has read these addresses before, and the game's code is never unloaded.
    let now = |p: &Patch| unsafe { AtomicU64::from_ptr(p.address as *mut u64) }.load(SeqCst);
    let undone = patches.iter().filter(|p| now(p) == p.before);
    undone
        .filter(|p| write_code(p.address, p.after))
        .map(|p| p.address)
        .collect()
}

/// Writes eight bytes of code at once, so that other threads run either the old or the new ones.
fn write_code(address: u64, code: u64) -> bool {
    let at = address as *mut u64;
    let mut old = 0;
    // SAFETY: only called for the start of functions that `install` has changed before, in the
    // same way. The page stays executable throughout.
    unsafe {
        if VirtualProtect(at.cast(), 8, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return false;
        }
        AtomicU64::from_ptr(at).store(code, SeqCst);
        VirtualProtect(at.cast(), 8, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at.cast(), 8);
    }
    true
}
