//! Observes calls to the game's functions that add items to the inventory.

use crate::process::Process;
use ac6rl_core::item::ItemId;
use ac6rl_core::memory::Memory;
use retour::RawDetour;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;
use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;

/// The functions that are observed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// `bool AddItem(const int* item, int quantity)`
    AddItem,
    /// Same parameters. Used for rewards, and tells the menu system about the item.
    AddItemAnnounced,
    /// `int (const int* item, int quantity, ...)`. Used for chests.
    AddFromChest,
    /// `int (Inventory*, const u32* handle, int quantity, ...)`. Both of the others lead here, but
    /// only for items not held yet. Also fills the inventories of enemy ACs.
    NewEntry,
}

const LAYERS: [Layer; 4] = [
    Layer::AddItem,
    Layer::AddItemAnnounced,
    Layer::AddFromChest,
    Layer::NewEntry,
];

#[derive(Clone, Debug)]
pub struct Call {
    pub layer: Layer,
    /// Unknown for `NewEntry`, which gets a handle instead.
    pub item: Option<ItemId>,
    pub quantity: i32,
    /// Return addresses, innermost first.
    pub callers: Vec<u64>,
}

/// None of the functions takes more than eight parameters. Extra ones are only copied from the
/// caller's stack and back, which is harmless.
type Function = unsafe extern "system" fn(u64, u64, u64, u64, u64, u64, u64, u64) -> u64;

struct Hook {
    original: Function,
    observer: Box<dyn Fn(Call) + Send + Sync>,
}

static HOOKS: [OnceLock<Hook>; 4] = [const { OnceLock::new() }; 4];

/// Calls `observer`, on the calling game thread, before each call to the function.
///
/// # Safety
/// `address` must be that of the game function `layer` stands for.
pub unsafe fn observe(
    layer: Layer,
    address: u64,
    observer: impl Fn(Call) + Send + Sync + 'static,
) -> Result<(), String> {
    let replacement: Function = match layer {
        Layer::AddItem => detoured::<0>,
        Layer::AddItemAnnounced => detoured::<1>,
        Layer::AddFromChest => detoured::<2>,
        Layer::NewEntry => detoured::<3>,
    };
    // SAFETY: the caller vouches for `address`; `replacement` has a compatible signature.
    let detour =
        unsafe { RawDetour::new(address as *const (), replacement as *const ()) }.map_err(|e| e.to_string())?;
    // SAFETY: the trampoline runs the original function.
    let original = unsafe { std::mem::transmute::<*const (), Function>(std::ptr::from_ref(detour.trampoline())) };
    let observer = Box::new(observer);
    if HOOKS[layer as usize].set(Hook { original, observer }).is_err() {
        return Err("already hooked".into());
    }
    // SAFETY: the hook is set, so `detoured` can run from here on.
    unsafe { detour.enable() }.map_err(|e| e.to_string())?;
    std::mem::forget(detour); // stays for the life of the process
    Ok(())
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn detoured<const LAYER: usize>(
    a1: u64,
    a2: u64,
    a3: u64,
    a4: u64,
    a5: u64,
    a6: u64,
    a7: u64,
    a8: u64,
) -> u64 {
    let Some(hook) = HOOKS[LAYER].get() else { return 0 };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let layer = LAYERS[LAYER];
        let (item, quantity) = match layer {
            Layer::AddItem | Layer::AddItemAnnounced | Layer::AddFromChest => {
                (Process.i32(a1).map(|id| ItemId(id as u32)), a2)
            }
            Layer::NewEntry => (None, a3),
        };
        (hook.observer)(Call {
            layer,
            item,
            quantity: quantity as i32,
            callers: callers(),
        });
    }));
    // SAFETY: forwards the game's own arguments.
    unsafe { (hook.original)(a1, a2, a3, a4, a5, a6, a7, a8) }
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

/// Where `MapItemMan` keeps the parts found in the mission, which the game shows after a win.
pub const POPUPS: u64 = 0x80;
/// Number of parts in that list. The game leaves out any beyond the sixth.
const POPUP_COUNT: u64 = 0xD0;
const MAX_POPUPS: u64 = 6;

/// Adds an item to the ones shown after the mission, like a chest does. False if the list is full.
///
/// # Safety
/// `push` must be the address of `PushPopup`, and `map_item_man` that of the object.
pub unsafe fn announce_later(push: u64, map_item_man: u64, item: ItemId) -> bool {
    #[repr(C)]
    struct Popup {
        item: u32,
        quantity: i32,
        unknown: u32,
    }
    if Process.u64(map_item_man + POPUP_COUNT).is_none_or(|n| n >= MAX_POPUPS) {
        return false;
    }
    let popup = Popup {
        item: item.0,
        quantity: 1,
        unknown: 0,
    };
    // SAFETY: the caller vouches for the function and the list, which has room left.
    unsafe {
        let push = std::mem::transmute::<*const (), unsafe extern "system" fn(u64, *const Popup)>(push as _);
        push(map_item_man + POPUPS, &popup);
    }
    true
}

#[inline(never)]
fn callers() -> Vec<u64> {
    let mut frames = [std::ptr::null_mut(); 24];
    // SAFETY: `frames` has room for the requested number of entries.
    let n = unsafe { RtlCaptureStackBackTrace(0, frames.len() as u32, frames.as_mut_ptr(), std::ptr::null_mut()) };
    frames[..usize::from(n)].iter().map(|f| *f as u64).collect()
}
