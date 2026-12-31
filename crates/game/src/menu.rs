//! Observes the steps that the game's menus and popups are made of.
//!
//! A menu is a chain of steps. Many are only created once the ones before are done, by a stored
//! function that returns the new step.

use crate::hook;
use crate::process::Process;
use ac6rl_core::memory::Memory;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

/// `Step** (const StdFunction*, Step** out, ...)`: calls a stored function.
type CreateStep = unsafe extern "system" fn(u64, u64, u64, u64) -> u64;

/// What a stored function runs, in an `std::function` of the Microsoft library.
const CALLABLE: u64 = 0x38;
const INVOKE: u64 = 0x10;
const HELD_WORDS: usize = 4;

#[derive(Clone, Debug)]
pub struct Step {
    /// The code that creates the step.
    pub creator: u64,
    /// The first values it was given to work with. Not all have to be in use.
    pub held: Vec<u64>,
    /// The new step, or null.
    pub step: u64,
}

struct Hook {
    original: CreateStep,
    observer: Box<dyn Fn(Step) + Send + Sync>,
}

static HOOK: OnceLock<Hook> = OnceLock::new();

/// Calls `observer`, on the game's thread, after each step is created.
///
/// # Safety
/// `address` must be that of the function described above.
pub unsafe fn observe(address: u64, observer: impl Fn(Step) + Send + Sync + 'static) -> Result<(), String> {
    let prepare = |original| {
        // SAFETY: the original has this signature, or fewer parameters.
        let original = unsafe { std::mem::transmute::<*const (), CreateStep>(original) };
        let observer = Box::new(observer);
        let _ = HOOK.set(Hook { original, observer });
    };
    // SAFETY: the caller vouches for the function.
    unsafe { hook::install(address, replacement as *const (), prepare) }
}

unsafe extern "system" fn replacement(function: u64, out: u64, a3: u64, a4: u64) -> u64 {
    let Some(hook) = HOOK.get() else { return 0 };
    // Read this first: the function may be gone once it has run.
    let before = catch_unwind(|| {
        let callable = Process.ptr(function + CALLABLE)?;
        let creator = Process.ptr(Process.ptr(callable)? + INVOKE)?;
        let held = (1..=HELD_WORDS as u64)
            .map_while(|i| Process.u64(callable + 8 * i))
            .collect();
        Some((creator, held))
    });
    // SAFETY: the game's own arguments.
    let result = unsafe { (hook.original)(function, out, a3, a4) };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Ok(Some((creator, held))) = before {
            let step = Process.u64(out).unwrap_or(0);
            (hook.observer)(Step { creator, held, step });
        }
    }));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    unsafe extern "system" fn invoke(callable: *const u64, out: *mut u64) -> *mut u64 {
        // SAFETY: only called with the arrays below.
        unsafe { out.write(callable.add(1).read() + 1) };
        out
    }

    #[inline(never)]
    unsafe extern "system" fn create(function: *const u64, out: *mut u64) -> *mut u64 {
        // SAFETY: as above.
        unsafe {
            let callable = function.add(7).read() as *const u64;
            let table = callable.read() as *const unsafe extern "system" fn(*const u64, *mut u64) -> *mut u64;
            table.add(2).read()(callable, out)
        }
    }

    #[test]
    fn reports_created_steps() {
        static SEEN: Mutex<Vec<Step>> = Mutex::new(Vec::new());
        let table = [0, 0, invoke as *const () as u64];
        let callable = [table.as_ptr() as u64, 41, 7, 8, 9];
        let mut function = [0u64; 8];
        function[7] = callable.as_ptr() as u64;
        let create = std::hint::black_box(create as unsafe extern "system" fn(*const u64, *mut u64) -> *mut u64);
        let mut out = 0;
        // SAFETY: stand-ins with the layout that the hook expects.
        unsafe {
            observe(create as *const () as u64, |s| SEEN.lock().unwrap().push(s)).unwrap();
            assert_eq!(create(function.as_ptr(), &mut out), &raw mut out);
        }
        assert_eq!(out, 42);
        let seen = SEEN.lock().unwrap();
        assert_eq!((seen[0].creator, seen[0].step), (table[2], 42));
        assert_eq!(seen[0].held, [41, 7, 8, 9]);
    }
}
