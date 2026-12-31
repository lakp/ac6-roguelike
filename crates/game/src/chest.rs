//! Changes what chests hold, just before the game hands it out.

use crate::hook;
use crate::process::Process;
use ac6rl_core::chest::Lot;
use ac6rl_core::memory::Memory;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

/// `void (MapItemMan*, const Lot*, ...)`. Adds each item of the lot, and notes it for the small
/// popup and the results screen.
type HandOut = unsafe extern "system" fn(u64, *const Lot, u64, u64) -> u64;

/// What to do once the lot was handed out.
pub type After = Box<dyn FnOnce()>;
type Change = Box<dyn Fn(&Lot) -> Option<(Lot, After)> + Send + Sync>;

struct Hook {
    original: HandOut,
    change: Change,
}

static HOOK: OnceLock<Hook> = OnceLock::new();

/// Lets `change`, called on the game's thread, replace each lot before it is handed out.
///
/// # Safety
/// `address` must be that of the function described above.
pub unsafe fn change_lots(address: u64, change: Change) -> Result<(), String> {
    if HOOK.get().is_some() {
        return Err("already hooked".into());
    }
    let prepare = |original| {
        // SAFETY: the original has this signature, or fewer parameters.
        let original = unsafe { std::mem::transmute::<*const (), HandOut>(original) };
        let _ = HOOK.set(Hook { original, change });
    };
    // SAFETY: the caller vouches for `address`.
    unsafe { hook::install(address, replacement as *const (), prepare) }
}

unsafe extern "system" fn replacement(manager: u64, lot: *const Lot, a3: u64, a4: u64) -> u64 {
    let Some(hook) = HOOK.get() else { return 0 };
    let readable = Process.bytes(lot as u64, size_of::<Lot>()).is_some();
    let changed = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: just checked, and any contents are valid.
        readable
            .then(|| unsafe { lot.read_unaligned() })
            .and_then(|l| (hook.change)(&l))
    }));
    let Some((new, after)) = changed.unwrap_or(None) else {
        // SAFETY: forwards the game's own arguments.
        return unsafe { (hook.original)(manager, lot, a3, a4) };
    };
    // SAFETY: the same, but for a lot that lives until the call returns, like the game's own.
    let result = unsafe { (hook.original)(manager, &new, a3, a4) };
    let _ = catch_unwind(AssertUnwindSafe(after));
    result
}
