//! The start of a new game, and what the player's AC is made of.

use crate::hook;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

/// `void (int mode, PlayerGameData*, int row)`. Gives the player the start of a new game, as the row
/// of `CharaInitParam` describes it. Runs before the title screen, too.
type Reset = unsafe extern "system" fn(u64, u64, u64, u64) -> u64;
/// Gets the mode and the row.
type Before = Box<dyn Fn(u32, u32) + Send + Sync>;

struct Hook {
    original: Reset,
    before: Before,
}

static HOOK: OnceLock<Hook> = OnceLock::new();

/// Runs `before` whenever the game is about to do this, on its thread.
///
/// # Safety
/// `address` must be that of the function described above.
pub unsafe fn before_reset(address: u64, before: Before) -> Result<(), String> {
    if HOOK.get().is_some() {
        return Err("already hooked".into());
    }
    let prepare = |original| {
        // SAFETY: the original has this signature, or fewer parameters.
        let original = unsafe { std::mem::transmute::<*const (), Reset>(original) };
        let _ = HOOK.set(Hook { original, before });
    };
    // SAFETY: the caller vouches for the function.
    unsafe { hook::install(address, replacement as *const (), prepare) }
}

unsafe extern "system" fn replacement(mode: u64, player: u64, row: u64, a4: u64) -> u64 {
    let Some(hook) = HOOK.get() else { return 0 };
    let _ = catch_unwind(AssertUnwindSafe(|| (hook.before)(mode as u32, row as u32)));
    // SAFETY: the game's own arguments.
    unsafe { (hook.original)(mode, player, row, a4) }
}

/// The game's functions for taking parts off the AC and out of the inventory.
#[derive(Clone, Copy, Debug)]
pub struct Functions {
    /// `(EquipGameData*, int slot, const Entry*, int index, int)`. Puts a part from the inventory in
    /// a slot, or nothing if the index is -1.
    pub equip: u64,
    /// `(EquipInventoryData*, int index, int quantity)`. Removes what is at this place.
    pub remove: u64,
}

/// Refers to an entry of the inventory.
#[repr(C)]
struct Entry {
    entry: u64,
    index: i32,
    unused: i32,
}

impl Functions {
    /// Empties a slot of the AC.
    ///
    /// # Safety
    /// The addresses must be right, as must `equipment` and `slot`. Must be called on the game's
    /// thread.
    pub unsafe fn empty(self, equipment: u64, slot: u32) {
        // SAFETY: the caller vouches for the rest. The game empties slots in the same way when it
        // loads an AC design.
        unsafe { self.fill(equipment, slot, 0, -1) }
    }

    /// Puts a part on the AC, in place of what is there.
    ///
    /// # Safety
    /// As above. `entry` must be the address of an entry of the inventory, and `index` its place.
    /// The slot must be one for that kind of part.
    pub unsafe fn equip(self, equipment: u64, slot: u32, entry: u64, index: u32) {
        // SAFETY: the caller vouches for everything.
        unsafe { self.fill(equipment, slot, entry, index as i32) }
    }

    unsafe fn fill(self, equipment: u64, slot: u32, entry: u64, index: i32) {
        type Equip = unsafe extern "system" fn(u64, u32, *const Entry, i32, i32) -> u64;
        let part = Entry {
            entry,
            index,
            unused: 0,
        };
        // SAFETY: the callers vouch for the function and what it gets.
        unsafe {
            let equip = std::mem::transmute::<*const (), Equip>(self.equip as _);
            equip(equipment, slot, &part, index, 0);
        }
    }

    /// Removes a part from the inventory.
    ///
    /// # Safety
    /// As above. The part must not be on the AC.
    pub unsafe fn remove(self, inventory: u64, index: u32) {
        type Remove = unsafe extern "system" fn(u64, u32, i32) -> u64;
        // SAFETY: the caller vouches for the function.
        unsafe {
            let remove = std::mem::transmute::<*const (), Remove>(self.remove as _);
            remove(inventory, index, 1);
        }
    }
}
