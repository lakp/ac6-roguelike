//! Makes everything but the player's AC die in one hit.

use crate::hook;
use crate::process::Process;
use ac6rl_core::memory::Memory;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// `(Health*, int newAp, ...)`. Runs when anyone's AP changes.
type SetHealth = unsafe extern "system" fn(u64, i32, u64, u64) -> u64;

/// A hit that was made fatal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub health: u64,
    /// AP before the hit, what the hit alone would have left, and what is left now.
    pub before: i32,
    pub normal: i32,
    pub after: i32,
}

/// Current AP in `Health`.
const CURRENT: u64 = 0x278;

struct Hook {
    original: SetHealth,
    /// Where the pointer to `WorldChrMan` is.
    characters: u64,
    observer: Box<dyn Fn(Hit) + Send + Sync>,
}

static HOOK: OnceLock<Hook> = OnceLock::new();
static ONE_HIT: AtomicBool = AtomicBool::new(false);

/// Turns it on or off. Applies to allies too. The first `observer` is told of each hit, on the
/// game's thread.
///
/// # Safety
/// `set_health` must be the address of the function described above, and `characters` that of the
/// pointer to `WorldChrMan`.
pub unsafe fn one_hit_kills(
    on: bool,
    set_health: u64,
    characters: u64,
    observer: impl Fn(Hit) + Send + Sync + 'static,
) -> Result<(), String> {
    ONE_HIT.store(on, Relaxed);
    if !on || HOOK.get().is_some() {
        return Ok(());
    }
    let prepare = |original| {
        // SAFETY: the original has this signature, or fewer parameters.
        let original = unsafe { std::mem::transmute::<*const (), SetHealth>(original) };
        let observer = Box::new(observer);
        let _ = HOOK.set(Hook {
            original,
            characters,
            observer,
        });
    };
    // SAFETY: the caller vouches for the function.
    unsafe { hook::install(set_health, replacement as *const (), prepare) }
}

/// The player's `Health`.
fn player(characters: u64) -> Option<u64> {
    let player = Process.ptr(Process.ptr(characters)? + 0xA5A0)?;
    Process.ptr(Process.ptr(player + 0x320)?)
}

unsafe extern "system" fn replacement(health: u64, new: i32, a3: u64, a4: u64) -> u64 {
    let Some(hook) = HOOK.get() else { return 0 };
    let ap = || Process.i32(health + CURRENT);
    let before = ap().filter(|before| ONE_HIT.load(Relaxed) && new < *before);
    let fatal = before.filter(|_| player(hook.characters).is_some_and(|p| p != health));
    // SAFETY: the game's own arguments, except for a valid amount of AP.
    let result = unsafe { (hook.original)(health, if fatal.is_some() { 0 } else { new }, a3, a4) };
    if let Some((before, after)) = fatal.zip(ap()) {
        let hit = Hit {
            health,
            before,
            normal: new,
            after,
        };
        let _ = catch_unwind(AssertUnwindSafe(|| (hook.observer)(hit)));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[inline(never)]
    extern "system" fn set_health(health: u64, new: i32) {
        // SAFETY: only called with the arrays below.
        unsafe { ((health + CURRENT) as *mut i32).write_volatile(new) };
    }

    #[test]
    fn only_others_die_in_one_hit() {
        static HITS: std::sync::Mutex<Vec<Hit>> = std::sync::Mutex::new(Vec::new());
        let health = |ap: i32| {
            let mut h = [0i32; 0x100];
            h[CURRENT as usize / 4] = ap;
            h
        };
        let (own, enemy) = (health(1000), health(1000));
        let address = |h: &[i32; 0x100]| h.as_ptr() as u64;
        let ap = |h: &[i32; 0x100]| Process.i32(address(h) + CURRENT).unwrap();
        let modules = [address(&own)];
        let mut character = [0u64; 0x100];
        character[0x320 / 8] = modules.as_ptr() as u64;
        let mut manager = vec![0u64; 0x2000];
        manager[0xA5A0 / 8] = character.as_ptr() as u64;
        let slot = [manager.as_ptr() as u64];
        let set = std::hint::black_box(set_health as extern "system" fn(u64, i32));

        // SAFETY: stand-ins with the layout that the hook expects.
        unsafe {
            one_hit_kills(true, set as *const () as u64, slot.as_ptr() as u64, |h| {
                HITS.lock().unwrap().push(h)
            })
            .unwrap()
        };
        set(address(&enemy), 1200);
        assert_eq!(ap(&enemy), 1200, "repairs work as usual");
        set(address(&enemy), 1199);
        set(address(&own), 999);
        assert_eq!((ap(&enemy), ap(&own)), (0, 999));
        let hit = Hit {
            health: address(&enemy),
            before: 1200,
            normal: 1199,
            after: 0,
        };
        assert_eq!(*HITS.lock().unwrap(), [hit]);
        // SAFETY: as above.
        unsafe { one_hit_kills(false, 0, 0, |_| {}).unwrap() };
        set(address(&enemy), 500);
        set(address(&enemy), 400);
        assert_eq!(ap(&enemy), 400);
    }
}
