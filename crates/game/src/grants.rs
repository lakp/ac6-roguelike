//! Observes calls to the game's add-item function.

use crate::process::Process;
use ac6rl_core::item::ItemId;
use ac6rl_core::memory::Memory;
use retour::RawDetour;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;
use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;

/// One call to the add-item function.
#[derive(Clone, Debug)]
pub struct Grant {
    pub item: Option<ItemId>,
    pub quantity: i32,
    /// Return addresses, innermost first.
    pub callers: Vec<u64>,
}

/// `void AddItem(const int* item, int quantity)`. The other parameters are passed
/// through untouched in case the real function takes more than is known.
type AddItem = unsafe extern "system" fn(u64, u64, u64, u64, u64, u64) -> u64;

struct Hook {
    original: AddItem,
    observer: Box<dyn Fn(Grant) + Send + Sync>,
}

static HOOK: OnceLock<Hook> = OnceLock::new();

/// Calls `observer`, on the calling game thread, before each grant.
///
/// # Safety
/// `add_item` must be the address of the game's add-item function.
pub unsafe fn observe(add_item: u64, observer: impl Fn(Grant) + Send + Sync + 'static) -> Result<(), String> {
    // SAFETY: the caller vouches for `add_item`; `detoured` has a compatible signature.
    let detour = unsafe { RawDetour::new(add_item as *const (), detoured as *const ()) }.map_err(|e| e.to_string())?;
    // SAFETY: the trampoline runs the original function.
    let original = unsafe { std::mem::transmute::<*const (), AddItem>(std::ptr::from_ref(detour.trampoline())) };
    if HOOK
        .set(Hook {
            original,
            observer: Box::new(observer),
        })
        .is_err()
    {
        return Err("already hooked".into());
    }
    // SAFETY: HOOK is set, so `detoured` can run from here on.
    unsafe { detour.enable() }.map_err(|e| e.to_string())?;
    std::mem::forget(detour); // stays for the life of the process
    Ok(())
}

unsafe extern "system" fn detoured(item: u64, quantity: u64, a3: u64, a4: u64, a5: u64, a6: u64) -> u64 {
    let Some(hook) = HOOK.get() else { return 0 };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        (hook.observer)(Grant {
            item: Process.i32(item).map(|id| ItemId(id as u32)),
            quantity: quantity as i32,
            callers: callers(),
        });
    }));
    // SAFETY: forwards the game's own arguments.
    unsafe { (hook.original)(item, quantity, a3, a4, a5, a6) }
}

#[inline(never)]
fn callers() -> Vec<u64> {
    let mut frames = [std::ptr::null_mut(); 24];
    // SAFETY: `frames` has room for the requested number of entries.
    let n = unsafe { RtlCaptureStackBackTrace(0, frames.len() as u32, frames.as_mut_ptr(), std::ptr::null_mut()) };
    frames[..usize::from(n)].iter().map(|f| *f as u64).collect()
}
