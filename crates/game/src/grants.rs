//! Observes calls to the game's functions that add items to the inventory.

use crate::hook;
use crate::process::Process;
use ac6rl_core::item::ItemId;
use ac6rl_core::memory::Memory;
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
    let slot = &HOOKS[layer as usize];
    if slot.get().is_some() {
        return Err("already hooked".into());
    }
    let prepare = |original| {
        // SAFETY: the original has this signature, or fewer parameters.
        let original = unsafe { std::mem::transmute::<*const (), Function>(original) };
        let observer = Box::new(observer);
        let _ = slot.set(Hook { original, observer });
    };
    // SAFETY: the caller vouches for `address`.
    unsafe { hook::install(address, replacement as *const (), prepare) }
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

/// Functions through which the game gives the player parts by itself. They return whether they did,
/// and there is no popup if not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grant {
    /// `bool (const int* item, bool)`. The garage's state machine calls it at fixed points in the
    /// story.
    Fixed,
    /// `bool (const int* item, int quantity)`
    Loghunt,
}

type Give = unsafe extern "system" fn(*const u32, u64, u64, u64) -> u64;

/// Decides whether the player may get an item.
pub type Allow = Box<dyn Fn(ItemId) -> bool + Send + Sync>;

struct Filter {
    original: Give,
    allow: Allow,
}

static FILTERS: [OnceLock<Filter>; 2] = [const { OnceLock::new() }; 2];

/// Lets the game give parts in this way only if `allow`, called on the game's thread, agrees.
///
/// # Safety
/// `address` must be that of the function `grant` stands for.
pub unsafe fn filter(grant: Grant, address: u64, allow: Allow) -> Result<(), String> {
    let slot = &FILTERS[grant as usize];
    let replacement: Give = match grant {
        Grant::Fixed => filtered::<0>,
        Grant::Loghunt => filtered::<1>,
    };
    if slot.get().is_some() {
        return Err("already hooked".into());
    }
    let prepare = |original| {
        // SAFETY: the original has this signature, or fewer parameters.
        let original = unsafe { std::mem::transmute::<*const (), Give>(original) };
        let _ = slot.set(Filter { original, allow });
    };
    // SAFETY: the caller vouches for `address`.
    unsafe { hook::install(address, replacement as *const (), prepare) }
}

unsafe extern "system" fn filtered<const GRANT: usize>(item: *const u32, a2: u64, a3: u64, a4: u64) -> u64 {
    let Some(filter) = FILTERS[GRANT].get() else { return 0 };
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

/// Where `MapItemMan` keeps the parts found in the mission, which the game shows after a win.
pub const POPUPS: u64 = 0x80;

#[inline(never)]
fn callers() -> Vec<u64> {
    let mut frames = [std::ptr::null_mut(); 24];
    // SAFETY: `frames` has room for the requested number of entries.
    let n = unsafe { RtlCaptureStackBackTrace(0, frames.len() as u32, frames.as_mut_ptr(), std::ptr::null_mut()) };
    frames[..usize::from(n)].iter().map(|f| *f as u64).collect()
}
