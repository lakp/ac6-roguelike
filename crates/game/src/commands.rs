//! Filters what the game's state machines tell it to do, and shows it to an observer.
//!
//! A state machine's command goes to a handler object, whose function for commands is the second in
//! its class's table. That entry is replaced here, not the function's code.

use crate::grants::Allow;
use crate::hook;
use crate::locate;
use crate::module::GameModule;
use crate::process::Process;
use ac6rl_core::item::ItemId;
use ac6rl_core::memory::Memory;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

/// `void (Handler*, Command*, Context*)`
type Handler = unsafe extern "system" fn(u64, u64, u64, u64) -> u64;

/// In a command's table of functions: its number, how many values it has, counting the number, and
/// the value at an index.
const NUMBER: u64 = 0x10;
const COUNT: u64 = 0x18;
const VALUE: u64 = 0x20;
/// What a handler starts with: it gets the command's number and compares it to the highest one.
const START: [u8; 14] = [
    0x48, 0x8B, 0x02, 0x48, 0x8B, 0xCA, 0xFF, 0x50, 0x10, 0x48, 0x63, 0xF0, 0x81, 0xFE,
];

/// Gives the player an item. Its values are the item's category, row and quantity.
const GIVE_ITEM: i32 = 250;

/// Gets a command's number and, if it asks for them, its values. `None` is one that is no number.
/// Returns whether the game is to run the command. Called on the game's thread.
pub type Observer = Box<dyn Fn(i32, &dyn Fn() -> Vec<Option<i32>>) -> bool + Send + Sync>;

struct Filter {
    original: Handler,
    allow: Allow,
    observer: Observer,
}

static FILTER: OnceLock<Filter> = OnceLock::new();

/// Where commands are now filtered.
#[derive(Clone, Debug)]
pub struct Installed {
    pub handler: u64,
    /// The entry that was replaced.
    pub entry: u64,
    /// Other functions that call the one for the command.
    pub others: Vec<u64>,
}

/// Lets state machines give the player an item only if `allow`, called on the game's thread, agrees.
/// `give` is the function that the command leads to. `observer` sees all commands of the same kind, and
/// can stop them.
///
/// # Safety
/// `give` must be that function.
pub unsafe fn filter_items(
    module: &GameModule,
    give: u64,
    allow: Allow,
    observer: Observer,
) -> Result<Installed, String> {
    let callers = locate::callers(module, give);
    let handlers: Vec<_> = callers.iter().copied().filter(|f| is_handler(*f)).collect();
    let [handler] = handlers[..] else {
        return Err(format!(
            "{} of {} callers handle commands",
            handlers.len(),
            callers.len()
        ));
    };
    let mut entries = locate::pointers(module, handler);
    // The first entry of the table, just before this one, is a function too.
    entries.retain(|e| Process.u64(e - 8).is_some_and(|f| module.is_code(f)));
    let [entry] = entries[..] else {
        return Err(format!("{} classes use the handler", entries.len()));
    };
    // SAFETY: the function starts like a handler, and calls the one the caller vouches for.
    let original = unsafe { std::mem::transmute::<*const (), Handler>(handler as _) };
    let filter = Filter {
        original,
        allow,
        observer,
    };
    if FILTER.set(filter).is_err() {
        return Err("already replaced".into());
    }
    // SAFETY: the entry holds the handler, which the replacement hands everything on to.
    unsafe { hook::replace_entry(entry, filtered as *const ()) }?;
    Ok(Installed {
        handler,
        entry,
        others: callers.into_iter().filter(|f| *f != handler).collect(),
    })
}

fn is_handler(function: u64) -> bool {
    const NEAR: usize = 0x80;
    let start = Process.bytes(function, NEAR).unwrap_or_default();
    memchr::memmem::find(&start, &START).is_some()
}

unsafe extern "system" fn filtered(handler: u64, command: u64, context: u64, a4: u64) -> u64 {
    let Some(filter) = FILTER.get() else { return 0 };
    let allowed = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the game passes a command.
        let Some(number) = (unsafe { call(command, NUMBER, 0) }) else {
            return true;
        };
        let number = number as i32;
        // SAFETY: as above.
        let values = || unsafe { values(command) };
        let wanted = (filter.observer)(number, &values);
        wanted && (number != GIVE_ITEM || given(&values()).is_none_or(|item| (filter.allow)(item)))
    }));
    if !allowed.unwrap_or(true) {
        return 0;
    }
    // SAFETY: forwards the game's own arguments.
    unsafe { (filter.original)(handler, command, context, a4) }
}

/// Calls one of a command's own functions, none of which changes anything.
///
/// # Safety
/// `command` must be a command, and `at` one of the three places above.
unsafe fn call(command: u64, at: u64, index: u32) -> Option<u64> {
    let function = Process.ptr(Process.ptr(command)? + at)?;
    // SAFETY: the caller vouches for the function.
    unsafe {
        let function = std::mem::transmute::<*const (), unsafe extern "system" fn(u64, u32) -> u64>(function as _);
        Some(function(command, index))
    }
}

/// The values that follow a command's number.
///
/// # Safety
/// `command` must be a command.
unsafe fn values(command: u64) -> Vec<Option<i32>> {
    const MOST: u32 = 16;
    // SAFETY: the caller vouches for the command.
    unsafe {
        let count = call(command, COUNT, 0).unwrap_or(0) as u32;
        let value = |index| call(command, VALUE, index).and_then(value);
        (1..count.min(MOST)).map(value).collect()
    }
}

/// The item that the command for it gives.
fn given(values: &[Option<i32>]) -> Option<ItemId> {
    let &[Some(category), Some(row), _, ..] = values else {
        return None;
    };
    Some(ItemId::from_lot(u8::try_from(category).ok()?, row as u32))
}

/// A number, followed by its type: 1 for `f32`, 2 for `i32`.
fn value(at: u64) -> Option<i32> {
    let number = Process.i32(at)?;
    match Process.i32(at + 8)? {
        1 => Some(f32::from_bits(number as u32) as i32),
        2 => Some(number),
        _ => None,
    }
}
