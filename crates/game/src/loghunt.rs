//! Changes the Loghunt rewards that the results screen shows.

use crate::hook;
use crate::process::Process;
use ac6rl_core::item::ItemId;
use ac6rl_core::loghunt::Reached;
use ac6rl_core::memory::Memory;
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

/// The game's functions for Loghunt rewards.
#[derive(Clone, Copy, Debug)]
pub struct Functions {
    /// `List* (Loghunt*, List* out)`. Gives the rewards that are due, and lists them in `out`. The
    /// results screen makes a large popup for each item in it.
    pub give_all: u64,
    /// `int (Loghunt*, const u32* item)`. Returns 1 if the player does not own it.
    pub state: u64,
    /// `void (List*, size_t more)`. Makes room for more items.
    pub grow: u64,
}

type GiveAll = unsafe extern "system" fn(u64, u64, u64, u64) -> u64;
type State = unsafe extern "system" fn(u64, u64, u64, u64) -> u64;
type Grow = unsafe extern "system" fn(u64, usize);

/// Gets the parts whose condition is met. Gives those that take their place, and returns them.
pub type Give = Box<dyn Fn(&[Reached]) -> Vec<ItemId> + Send + Sync>;

/// What to do about the rewards.
pub struct Changes {
    /// Whether the game must not give this itself.
    pub is_replaced: fn(ItemId) -> bool,
    pub give: Give,
    /// Gets the parts that could not be added to the game's list.
    pub unlisted: fn(&[ItemId]),
}

struct Hook {
    give_all: GiveAll,
    grow: u64,
    changes: Changes,
}

static STATE: OnceLock<State> = OnceLock::new();
static HOOK: OnceLock<Hook> = OnceLock::new();

thread_local! {
    /// The parts to replace, while `give_all` runs on this thread.
    static REACHED: RefCell<Option<Vec<Reached>>> = const { RefCell::new(None) };
}

/// Replaces rewards from now on.
///
/// # Safety
/// The addresses must be those of the functions described above.
pub unsafe fn replace(functions: Functions, changes: Changes) -> Result<(), String> {
    if HOOK.get().is_some() || STATE.get().is_some() {
        return Err("already hooked".into());
    }
    // SAFETY (all): the caller vouches for the addresses. The originals have these signatures, or
    // fewer parameters.
    let prepare = |original| {
        let _ = STATE.set(unsafe { std::mem::transmute::<*const (), State>(original) });
    };
    // Changes nothing yet: that takes the other hook.
    unsafe { hook::install(functions.state, state as *const (), prepare) }?;
    let prepare = |original| {
        let give_all = unsafe { std::mem::transmute::<*const (), GiveAll>(original) };
        let grow = functions.grow;
        let _ = HOOK.set(Hook {
            give_all,
            grow,
            changes,
        });
    };
    unsafe { hook::install(functions.give_all, give_all as *const (), prepare) }
}

unsafe extern "system" fn state(loghunt: u64, item: u64, a3: u64, a4: u64) -> u64 {
    const MISSING: u32 = 1;
    /// Not yet available. The game then moves on to the next reward.
    const LOCKED: u64 = 0;
    let Some(original) = STATE.get() else { return LOCKED };
    // The game may reuse the item's memory during the call.
    let id = Process.i32(item).map(|id| ItemId(id as u32));
    // SAFETY: forwards the game's own arguments.
    let state = unsafe { original(loghunt, item, a3, a4) };
    let replaced = catch_unwind(AssertUnwindSafe(|| {
        let part = id.filter(|id| HOOK.get().is_some_and(|h| (h.changes.is_replaced)(*id)));
        REACHED.with_borrow_mut(|reached| {
            let Some((part, reached)) = part.zip(reached.as_mut()) else {
                return false;
            };
            reached.push(Reached {
                part,
                missing: state as u32 == MISSING,
            });
            true
        })
    }));
    if replaced.unwrap_or(false) { LOCKED } else { state }
}

unsafe extern "system" fn give_all(loghunt: u64, out: u64, a3: u64, a4: u64) -> u64 {
    let Some(hook) = HOOK.get() else { return out };
    REACHED.set(Some(Vec::new()));
    // SAFETY: forwards the game's own arguments.
    let list = unsafe { (hook.give_all)(loghunt, out, a3, a4) };
    let reached = REACHED.take().unwrap_or_default();
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let parts = (hook.changes.give)(&reached);
        // SAFETY: the game has just made the list, and only this thread knows it.
        let listed = parts
            .iter()
            .take_while(|p| unsafe { append(hook.grow, list, **p) })
            .count();
        (hook.changes.unlisted)(&parts[listed..]);
    }));
    list
}

/// Adds an item to the end of one of the game's lists. Returns whether there was room.
///
/// # Safety
/// `list` must be such a list of 32-bit numbers, and `grow` the function that makes room in it.
unsafe fn append(grow: u64, list: u64, item: ItemId) -> bool {
    const END: u64 = 0x10;
    const CAPACITY: u64 = 0x18;
    let is_full = || Some(Process.u64(list + END)? == Process.u64(list + CAPACITY)?);
    // SAFETY: the caller vouches for the list and the function.
    unsafe {
        if is_full() == Some(true) {
            std::mem::transmute::<*const (), Grow>(grow as _)(list, 1);
        }
        let Some(end) = Process.ptr(list + END).filter(|_| is_full() == Some(false)) else {
            return false;
        };
        (end as *mut u32).write(item.0);
        ((list + END) as *mut u64).write(end + 4);
    }
    true
}
