//! Gives the player items, and keeps the game from giving some.

use crate::hook::Slot;
use ac6rl_core::item::ItemId;

/// Decides whether the player may get an item.
pub type Allow = Box<dyn Fn(ItemId) -> bool + Send + Sync>;

/// `vector<int>* (vector<int>* out, const int* dlc)`. On each visit to the garage, the game gives the parts on this
/// list to a player who owns the DLC, and seems to take them from one who does not. It has no other use.
type DlcParts = unsafe extern "system" fn(u64, *const i32) -> u64;

static DLC_PARTS: Slot<DlcParts> = Slot::new();

/// Makes the list of parts that belong to a DLC empty, whatever the DLC.
///
/// # Safety
/// `address` must be that of the function described above.
pub unsafe fn hide_dlc_parts(address: u64) -> Result<(), String> {
    // SAFETY: the caller vouches for `address`.
    unsafe { DLC_PARTS.install(address, no_parts, ()) }
}

unsafe extern "system" fn no_parts(out: u64, _dlc: *const i32) -> u64 {
    /// No DLC has this number, so the game makes an empty list for it.
    const NONE: i32 = -1;
    // SAFETY: the list is the game's own, made by its function.
    DLC_PARTS
        .get()
        .map_or(out, |hook| unsafe { (hook.original)(out, &NONE) })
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
