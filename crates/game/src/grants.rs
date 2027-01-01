//! Gives the player items, and keeps the game from giving some.

use crate::hook;
use crate::process::Process;
use ac6rl_core::item::ItemId;
use ac6rl_core::memory::Memory;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

/// `bool (const int* item, bool)`. The garage's state machine calls it at fixed points in the story, and
/// the garage itself for the parts of each DLC the player owns.
/// Returns whether the player got the item.
type GiveFixed = unsafe extern "system" fn(*const u32, u64, u64, u64) -> u64;

/// Decides whether the player may get an item.
pub type Allow = Box<dyn Fn(ItemId) -> bool + Send + Sync>;

struct Filter {
    original: GiveFixed,
    allow: Allow,
}

static FILTER: OnceLock<Filter> = OnceLock::new();

/// Lets the game give parts at fixed points only if `allow`, called on the game's thread, agrees.
///
/// # Safety
/// `address` must be that of the function described above.
pub unsafe fn filter_fixed(address: u64, allow: Allow) -> Result<(), String> {
    if FILTER.get().is_some() {
        return Err("already hooked".into());
    }
    let prepare = |original| {
        // SAFETY: the original has this signature, or fewer parameters.
        let original = unsafe { std::mem::transmute::<*const (), GiveFixed>(original) };
        let _ = FILTER.set(Filter { original, allow });
    };
    // SAFETY: the caller vouches for `address`.
    unsafe { hook::install(address, filtered as *const (), prepare) }
}

unsafe extern "system" fn filtered(item: *const u32, a2: u64, a3: u64, a4: u64) -> u64 {
    let Some(filter) = FILTER.get() else { return 0 };
    let id = Process.i32(item as u64).map(|id| ItemId(id as u32));
    let allowed = catch_unwind(AssertUnwindSafe(|| id.is_none_or(|id| (filter.allow)(id))));
    if !allowed.unwrap_or(true) {
        return 0;
    }
    // SAFETY: forwards the game's own arguments.
    unsafe { (filter.original)(item, a2, a3, a4) }
}

/// Adds one of an item through the add-item function at `address`.
///
/// # Safety
/// `address` must be that of `AddItem` or `AddItemAnnounced`, and the player must be in the garage
/// or in a mission, at a moment when the game is not adding items itself.
pub unsafe fn give(address: u64, item: ItemId) {
    let id = item.0;
    // SAFETY: the caller vouches for the function, whose parameters these are.
    unsafe {
        let add = std::mem::transmute::<*const (), unsafe extern "system" fn(*const u32, i32) -> bool>(address as _);
        add(&id, 1);
    }
}
