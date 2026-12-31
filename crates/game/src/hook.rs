//! Replaces functions of the game.

use crate::process::Process;
use ac6rl_core::memory::Memory;
use retour::RawDetour;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, PoisonError};
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Eight bytes that were changed: the start of a replaced function, or an entry in a class's table
/// of functions.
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

/// Makes the entry at `slot` of a class's table of functions point to `replacement`. This changes no
/// code, so the game's copy protection, which looks after code, does not mind.
///
/// # Safety
/// `slot` must be such an entry, and `replacement` a function that can take the place of its own.
pub unsafe fn replace_entry(slot: u64, replacement: *const ()) -> Result<(), String> {
    let before = Process.u64(slot).filter(|_| slot.is_multiple_of(8));
    let before = before.ok_or("the entry cannot be read")?;
    let after = replacement as u64;
    // SAFETY: the caller vouches for the entry.
    if !unsafe { change(slot, 8, || AtomicU64::from_ptr(slot as *mut u64).store(after, SeqCst)) } {
        return Err("the entry cannot be changed".into());
    }
    let patch = Patch {
        address: slot,
        before,
        after,
    };
    PATCHES.lock().unwrap_or_else(PoisonError::into_inner).push(patch);
    Ok(())
}

/// Makes the changes again that the game has undone, and returns where they are. Places that hold
/// anything but their original contents are left alone.
pub fn repair() -> Vec<u64> {
    let patches = PATCHES.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: the address was read before, and the game's executable is never unloaded.
    let word = |p: &Patch| unsafe { AtomicU64::from_ptr(p.address as *mut u64) };
    let undone = patches.iter().filter(|p| word(p).load(SeqCst) == p.before);
    undone
        // SAFETY: makes the same change as before. All eight bytes change at once, so that other
        // threads see either the old or the new ones.
        .filter(|p| unsafe { change(p.address, 8, || word(p).store(p.after, SeqCst)) })
        .map(|p| p.address)
        .collect()
}

/// Lets `write` change `length` bytes of the game's executable.
///
/// # Safety
/// The address must be inside the executable, and the game must tolerate the change.
pub(crate) unsafe fn change(address: u64, length: usize, write: impl FnOnce()) -> bool {
    let at = address as *mut std::ffi::c_void;
    let mut old = 0;
    // SAFETY: the page stays executable throughout; the caller vouches for the rest.
    unsafe {
        if VirtualProtect(at, length, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return false;
        }
        write();
        VirtualProtect(at, length, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at, length);
    }
    true
}
