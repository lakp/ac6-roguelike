//! Runs jobs on the game's own thread, and follows the windows that open there.
//!
//! Every open menu window is a step that the game runs once per frame. The function for that is replaced here, so
//! that other work can follow right after a window, where it cannot get in the way of the game's own. There are windows
//! in menus and loading screens as well as during missions.

use crate::hook;
use crate::process::Process;
use ac6rl_core::memory::Memory;
use ac6rl_core::pause::Opening;
use ac6rl_core::windows::Windows;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

/// `u64* (Step*, u64* status, Clock*)`: does one frame's work.
pub(crate) type Run = unsafe extern "system" fn(u64, *mut u64, *mut Clock, u64) -> u64;

/// Time since the last frame. The function that gets it also destroys it.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Clock {
    pub table: u64,
    pub seconds: u64,
}

/// In a step: the parent of its window, and the window while that is open. A parent is not itself a window: it has its
/// list of children where a window has a counter.
pub(crate) const PARENT: u64 = 0x50;
pub(crate) const WINDOW: u64 = 0x130;
/// The status with which the game closes windows by itself, also when one cannot be opened.
pub(crate) const CLOSED: u64 = 3;
/// The status while a step is not done.
pub(crate) const RUNNING: u64 = 1;

/// A window that has opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub step: u64,
    pub window: u64,
    pub parent: u64,
}

/// What follows a window's step, each time that has run.
pub(crate) struct Ran<'a> {
    pub step: u64,
    /// The parent of its window, or 0 if the window is not open.
    pub parent: u64,
    pub now: Clock,
    pub windows: &'a Windows,
}

type Follower = Box<dyn Fn(&Ran) + Send + Sync>;
type Guard = Box<dyn Fn(u64) -> Opening + Send + Sync>;
pub type Job = Box<dyn FnOnce() + Send>;

struct Hook {
    original: Run,
    opened: Box<dyn Fn(Window) + Send + Sync>,
}

static HOOK: OnceLock<Hook> = OnceLock::new();
static FOLLOWER: OnceLock<Follower> = OnceLock::new();
static GUARD: OnceLock<Guard> = OnceLock::new();
static WINDOWS: Mutex<Windows> = Mutex::new(Windows::new());
static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());
/// Set while the hook does its own work, which can lead back to the hook.
static BUSY: AtomicBool = AtomicBool::new(false);

fn windows() -> MutexGuard<'static, Windows> {
    WINDOWS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Has to be called once before anything else here works. `opened` is called for each window that opens.
///
/// # Safety
/// `address` must be that of the function that runs window steps.
pub unsafe fn install(address: u64, opened: impl Fn(Window) + Send + Sync + 'static) -> Result<(), String> {
    if is_available() {
        return Err("already hooked".into());
    }
    let prepare = |original| {
        // SAFETY: the original has this signature, with one parameter less.
        let original = unsafe { std::mem::transmute::<*const (), Run>(original) };
        let opened = Box::new(opened);
        let _ = HOOK.set(Hook { original, opened });
    };
    // SAFETY: the caller vouches for the function.
    unsafe { hook::install(address, replacement as *const (), prepare) }
}

/// Whether jobs can run at all. If not, they never will.
pub fn is_available() -> bool {
    HOOK.get().is_some()
}

/// Runs `job` right after the next window has run. A job can add another, which then runs after the window after that.
/// There is no other way to run one: without the game's thread, the job is dropped. Returns whether it will run.
pub fn run(job: Job) -> bool {
    let available = is_available();
    if available {
        JOBS.lock().unwrap_or_else(PoisonError::into_inner).push(job);
    }
    available
}

/// Number of frames in which a window was seen.
pub fn frames() -> u64 {
    windows().frame()
}

/// Has `guard` decide, on the game's thread, whether the window of a step may open. It gets the step's address.
/// Only the first guard counts.
pub fn guard(guard: impl Fn(u64) -> Opening + Send + Sync + 'static) {
    let _ = GUARD.set(Box::new(guard));
}

/// Calls `follower` each time a window has run. Only the first one counts.
pub(crate) fn follow(follower: impl Fn(&Ran) + Send + Sync + 'static) {
    let _ = FOLLOWER.set(Box::new(follower));
}

/// What the guard says about a step. Steps with an open window go on.
fn opening(step: u64) -> Opening {
    let guard = GUARD.get().filter(|_| Process.ptr(step + WINDOW).is_none());
    guard.map_or(Opening::Allow, |guard| {
        catch_unwind(AssertUnwindSafe(|| guard(step))).unwrap_or(Opening::Allow)
    })
}

unsafe extern "system" fn replacement(step: u64, status: *mut u64, clock: *mut Clock, a4: u64) -> u64 {
    let Some(hook) = HOOK.get() else { return 0 };
    // SAFETY: the game passes a valid clock.
    let now = unsafe { clock.read() };
    let instead = match opening(step) {
        Opening::Allow => None,
        Opening::Refuse | Opening::Photo => Some(CLOSED),
        Opening::Wait => Some(RUNNING),
    };
    let result = match instead {
        // SAFETY: the game's own arguments.
        None => unsafe { (hook.original)(step, status, clock, a4) },
        Some(instead) => {
            // SAFETY: the original would write it there, and return where that is.
            unsafe { status.write(instead) };
            status as u64
        }
    };
    if !BUSY.swap(true, Relaxed) {
        // SAFETY: the status has just been written.
        let running = is_running(unsafe { status.read() });
        // First, so that a popup asked for by a job can open right away.
        // Not in the loop's head, where the lock would be held while a job adds another.
        let jobs = std::mem::take(&mut *JOBS.lock().unwrap_or_else(PoisonError::into_inner));
        for job in jobs {
            let _ = catch_unwind(AssertUnwindSafe(job));
        }
        let _ = catch_unwind(AssertUnwindSafe(|| hook.ran(step, running, now)));
        BUSY.store(false, Relaxed);
    }
    result
}

impl Hook {
    fn ran(&self, step: u64, running: bool, now: Clock) {
        let mut windows = windows();
        let window = Process.ptr(step + WINDOW).filter(|_| running);
        let parent = window.and_then(|_| Process.ptr(step + PARENT)).unwrap_or_default();
        let is_new = windows.ran(step, window.is_some());
        if let Some(window) = window.filter(|_| is_new) {
            (self.opened)(Window { step, window, parent });
        }
        if let Some(follower) = FOLLOWER.get() {
            follower(&Ran {
                step,
                parent,
                now,
                windows: &windows,
            });
        }
    }
}

/// A status is a state and a value. While a step is running these are 1 and 0.
pub(crate) fn is_running(status: u64) -> bool {
    matches!((status as u32, (status >> 32) as u32), (1, 0) | (0, 1))
}
