//! Observes calls to one of the game's functions.

use crate::grants::callers;
use crate::hook;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

/// A function with up to four parameters, none of which is a fraction.
type Function = unsafe extern "system" fn(u64, u64, u64, u64) -> u64;
/// Gets the parameters, and the return addresses, innermost first.
pub type Observer = Box<dyn Fn([u64; 4], Vec<u64>) + Send + Sync>;

static HOOK: OnceLock<(Function, Observer)> = OnceLock::new();

/// Calls `observer`, on the game's thread, before each call to the function. Works for one function.
///
/// # Safety
/// `address` must be that of such a function.
pub unsafe fn observe(address: u64, observer: Observer) -> Result<(), String> {
    if HOOK.get().is_some() {
        return Err("already in use".into());
    }
    let prepare = |original| {
        // SAFETY: the original has this signature, or fewer parameters.
        let original = unsafe { std::mem::transmute::<*const (), Function>(original) };
        let _ = HOOK.set((original, observer));
    };
    // SAFETY: the caller vouches for `address`.
    unsafe { hook::install(address, called as *const (), prepare) }
}

unsafe extern "system" fn called(a1: u64, a2: u64, a3: u64, a4: u64) -> u64 {
    let Some((original, observer)) = HOOK.get() else {
        return 0;
    };
    let _ = catch_unwind(AssertUnwindSafe(|| observer([a1, a2, a3, a4], callers())));
    // SAFETY: forwards the game's own arguments.
    unsafe { original(a1, a2, a3, a4) }
}
