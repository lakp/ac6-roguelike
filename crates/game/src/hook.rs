//! Replaces functions of the game.
//!
//! Each replacement has a [`Slot`] in a `static`, which holds the original function and what else the replacement needs.
//!
//! Where a change takes two functions, either both are replaced or the game works as before: the one that only helps is
//! replaced first, and does nothing until the slot of the other [is installed](Slot::is_installed).

use crate::process::Process;
use ac6rl_core::memory::Memory;
use retour::RawDetour;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock, PoisonError};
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

/// The type of a function in the game.
pub trait Function: Copy + Send + Sync + 'static {
    fn address(self) -> *const ();

    /// # Safety
    /// `address` must be that of a function of this type.
    unsafe fn at(address: *const ()) -> Self;
}

macro_rules! functions {
    ($(($($parameter:ident)*))*) => {$(
        impl<Out: 'static, $($parameter: 'static),*> Function for unsafe extern "system" fn($($parameter),*) -> Out {
            fn address(self) -> *const () {
                self as *const ()
            }

            unsafe fn at(address: *const ()) -> Self {
                // SAFETY: the caller vouches for the type, and it is that of a pointer.
                unsafe { std::mem::transmute::<*const (), Self>(address) }
            }
        }
    )*};
}
functions! { (A) (A B) (A B C) (A B C D) (A B C D E F) (A B C D E F G H) }

/// What a replacement needs.
pub struct Hook<F, S> {
    /// The function that was replaced.
    pub original: F,
    pub state: S,
}

/// The place of one replacement, which is for the life of the process.
pub struct Slot<F, S = ()> {
    hook: OnceLock<Hook<F, S>>,
    installed: AtomicBool,
}

impl<F: Function, S> Slot<F, S> {
    #[expect(clippy::new_without_default, reason = "these are for statics")]
    pub const fn new() -> Self {
        Self {
            hook: OnceLock::new(),
            installed: AtomicBool::new(false),
        }
    }

    /// For the replacement, which never runs without it.
    pub fn get(&self) -> Option<&Hook<F, S>> {
        self.hook.get()
    }

    /// Whether the game calls the replacement.
    pub fn is_installed(&self) -> bool {
        self.installed.load(SeqCst)
    }

    /// Makes calls to the function at `address` go to `replacement`. Works once.
    ///
    /// # Safety
    /// `address` must be the start of a function of this type, or of one with fewer parameters. `replacement` must be
    /// able to take its place.
    pub unsafe fn install(&self, address: u64, replacement: F, state: S) -> Result<(), String> {
        let before = Process.u64(address);
        // SAFETY: the caller vouches for both functions.
        let detour = unsafe { RawDetour::new(address as *const (), replacement.address()) };
        let detour = detour.map_err(|e| e.to_string())?;
        // SAFETY: this stands for the function at `address`.
        self.fill(unsafe { F::at(std::ptr::from_ref(detour.trampoline())) }, state)?;
        // SAFETY: as above, and the replacement has what it needs.
        unsafe { detour.enable() }.map_err(|e| e.to_string())?;
        std::mem::forget(detour);
        // Functions start at multiples of 16, so that these bytes can be written in one go.
        if let Some((before, after)) = before.zip(Process.u64(address))
            && address.is_multiple_of(8)
        {
            remember(Patch { address, before, after });
        }
        self.installed.store(true, SeqCst);
        Ok(())
    }

    /// Makes an entry of a class's table of functions point to `replacement`. Works once. This changes no code, so the
    /// game's copy protection, which looks after code, does not mind.
    ///
    /// # Safety
    /// `entry` must be that of a function of this type, or of one with fewer parameters. `replacement` must be able to
    /// take its place.
    pub unsafe fn install_entry(&self, entry: u64, replacement: F, state: S) -> Result<(), String> {
        let before = Process.ptr(entry).filter(|_| entry.is_multiple_of(8));
        let before = before.ok_or("the entry cannot be read")?;
        let after = replacement.address() as u64;
        // SAFETY: the caller vouches for the entry.
        self.fill(unsafe { F::at(before as *const ()) }, state)?;
        // SAFETY: as above, and the replacement has what it needs.
        if !unsafe { change(entry, 8, || AtomicU64::from_ptr(entry as *mut u64).store(after, SeqCst)) } {
            return Err("the entry cannot be changed".into());
        }
        remember(Patch {
            address: entry,
            before,
            after,
        });
        self.installed.store(true, SeqCst);
        Ok(())
    }

    fn fill(&self, original: F, state: S) -> Result<(), String> {
        let hook = Hook { original, state };
        self.hook.set(hook).map_err(|_| "already hooked".into())
    }
}

fn remember(patch: Patch) {
    PATCHES.lock().unwrap_or_else(PoisonError::into_inner).push(patch);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::hint::black_box;

    type Add = unsafe extern "system" fn(u64) -> u64;

    #[inline(never)]
    unsafe extern "system" fn one_more(n: u64) -> u64 {
        black_box(n) + 1
    }

    static CODE: Slot<Add, u64> = Slot::new();
    static ENTRY: Slot<Add, u64> = Slot::new();

    unsafe extern "system" fn in_code(n: u64) -> u64 {
        let hook = CODE.get().unwrap();
        // SAFETY: the stand-in.
        unsafe { (hook.original)(n) + hook.state }
    }

    unsafe extern "system" fn in_entry(n: u64) -> u64 {
        let hook = ENTRY.get().unwrap();
        // SAFETY: the stand-in.
        unsafe { (hook.original)(n) + hook.state }
    }

    #[test]
    fn a_function_is_replaced_once() {
        let function = black_box(one_more as Add);
        // SAFETY: a stand-in, and an address where nothing is, which is refused.
        unsafe {
            assert!(CODE.install(8, in_code, 5).is_err());
            assert!(!CODE.is_installed() && CODE.get().is_none(), "can still be used");
            CODE.install(function.address() as u64, in_code, 10).unwrap();
            assert!(CODE.install(function.address() as u64, in_code, 20).is_err());
            assert_eq!(function(1), 12);
        }
        assert!(CODE.is_installed());
    }

    unsafe extern "system" fn two_more(n: u64) -> u64 {
        n + 2
    }

    #[test]
    fn an_entry_is_replaced_once() {
        let mut table = [two_more as Add];
        let entry = table.as_mut_ptr() as u64;
        // SAFETY: a stand-in, and an address where nothing is, which is refused.
        unsafe {
            assert!(ENTRY.install_entry(8, in_entry, 5).is_err());
            assert!(!ENTRY.is_installed() && ENTRY.get().is_none(), "can still be used");
            ENTRY.install_entry(entry, in_entry, 10).unwrap();
            assert!(ENTRY.install_entry(entry, in_entry, 20).is_err());
            assert_eq!(black_box(&table)[0](1), 13);
        }
        assert!(ENTRY.is_installed());
    }
}
