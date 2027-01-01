//! Observes calls to some of the game's functions.

use crate::hook;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;
use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;

/// A function with up to six parameters, none of which is a fraction. The last two are on the stack, where
/// reading them does no harm if the function has fewer.
type Function = unsafe extern "system" fn(u64, u64, u64, u64, u64, u64) -> u64;
/// Gets the first four parameters, and the return addresses, innermost first.
pub type Observer = Box<dyn Fn([u64; 4], Vec<u64>) + Send + Sync>;

/// How many functions can be observed.
const MOST: usize = 2;
static HOOKS: [OnceLock<(Function, Observer)>; MOST] = [const { OnceLock::new() }; MOST];

/// Calls `observer`, on the game's thread, before each call to the function. `SLOT` has to be a different
/// one for each function.
///
/// # Safety
/// `address` must be that of such a function.
pub unsafe fn observe<const SLOT: usize>(address: u64, observer: Observer) -> Result<(), String> {
    const { assert!(SLOT < MOST) };
    if HOOKS[SLOT].get().is_some() {
        return Err("already in use".into());
    }
    let prepare = |original| {
        // SAFETY: the original has this signature, or fewer parameters.
        let original = unsafe { std::mem::transmute::<*const (), Function>(original) };
        let _ = HOOKS[SLOT].set((original, observer));
    };
    // SAFETY: the caller vouches for `address`.
    unsafe { hook::install(address, called::<SLOT> as *const (), prepare) }
}

unsafe extern "system" fn called<const SLOT: usize>(a1: u64, a2: u64, a3: u64, a4: u64, a5: u64, a6: u64) -> u64 {
    let Some((original, observer)) = HOOKS[SLOT].get() else {
        return 0;
    };
    let _ = catch_unwind(AssertUnwindSafe(|| observer([a1, a2, a3, a4], callers())));
    // SAFETY: forwards the game's own arguments.
    unsafe { original(a1, a2, a3, a4, a5, a6) }
}

/// Return addresses, innermost first.
#[inline(never)]
pub fn callers() -> Vec<u64> {
    let mut frames = [std::ptr::null_mut(); 24];
    // SAFETY: `frames` has room for the requested number of entries.
    let n = unsafe { RtlCaptureStackBackTrace(0, frames.len() as u32, frames.as_mut_ptr(), std::ptr::null_mut()) };
    frames[..usize::from(n)].iter().map(|f| *f as u64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static SEEN: Mutex<Vec<(u64, [u64; 4])>> = Mutex::new(Vec::new());

    #[inline(never)]
    extern "system" fn sum(a: u64, b: u64, c: u64, d: u64, e: u64) -> u64 {
        std::hint::black_box([a, b, c, d, e]).iter().sum()
    }

    #[inline(never)]
    extern "system" fn double(a: u64) -> u64 {
        2 * std::hint::black_box(a)
    }

    #[test]
    fn functions_work_as_before() {
        let sum = std::hint::black_box(sum as extern "system" fn(u64, u64, u64, u64, u64) -> u64);
        let double = std::hint::black_box(double as extern "system" fn(u64) -> u64);
        let note = |which| -> Observer { Box::new(move |values, _| SEEN.lock().unwrap().push((which, values))) };
        // SAFETY: both are such functions.
        unsafe {
            observe::<0>(sum as usize as u64, note(0)).unwrap();
            observe::<1>(double as usize as u64, note(1)).unwrap();
            assert!(observe::<1>(double as usize as u64, note(1)).is_err());
        }
        assert_eq!((sum(1, 2, 3, 4, 5), double(21)), (15, 42));
        let seen = SEEN.lock().unwrap();
        assert_eq!(seen[0], (0, [1, 2, 3, 4]));
        assert_eq!((seen[1].0, seen[1].1[0], seen.len()), (1, 21, 2));
    }
}
