//! Shows the game's large popup for a new part, as the results screen does.
//!
//! Every open menu window is a step that the game runs once per frame. The popup is such a step
//! too, and needs a parent to be drawn in. So once any window is open, the popup is created with
//! the same parent as that window, its host, and runs right after it until the player closes it.

use crate::hook;
use crate::process::Process;
use ac6rl_core::item::ItemId;
use ac6rl_core::memory::Memory;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

/// `u64* (Step*, u64* status, Clock*)`: does one frame's work.
type Run = unsafe extern "system" fn(u64, *mut u64, *mut Clock, u64) -> u64;
/// `Step** (Step** out, Parent*, const Vector* items)`: one popup for each item.
type Create = unsafe extern "system" fn(*mut u64, u64, *const [u64; 4]) -> u64;

/// Time since the last frame. The function that gets it also destroys it.
#[repr(C)]
#[derive(Clone, Copy)]
struct Clock {
    table: u64,
    seconds: u64,
}

/// In a step: its reference count, the parent of its window, and the window while that is open.
/// A parent is not itself a window: it has its list of children where a window has a counter.
const REFERENCES: u64 = 0x8;
const PARENT: u64 = 0x50;
const WINDOW: u64 = 0x130;
/// In a step's table of functions.
const RUN: u64 = 0x10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Opened {
        item: ItemId,
        parent: u64,
    },
    Closed {
        status: u64,
    },
    /// The game made no popup for this item.
    Refused {
        item: ItemId,
    },
    /// The host window closed first.
    Lost,
}

struct Hook {
    original: Run,
    create: Create,
    observer: Box<dyn Fn(Event) + Send + Sync>,
}

#[derive(Debug)]
struct Open {
    popup: u64,
    /// The step of the host window.
    host: u64,
}

#[derive(Debug)]
struct State {
    waiting: VecDeque<ItemId>,
    open: Option<Open>,
}

static HOOK: OnceLock<Hook> = OnceLock::new();
static STATE: Mutex<State> = Mutex::new(State {
    waiting: VecDeque::new(),
    open: None,
});
static ALLOWED: AtomicBool = AtomicBool::new(false);
static OPEN: AtomicBool = AtomicBool::new(false);
/// Set while the hook does its own work, which can lead back to the hook.
static BUSY: AtomicBool = AtomicBool::new(false);
static FRAMES: AtomicU64 = AtomicU64::new(0);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Shows a popup for `item` as soon as one is allowed and a window is open.
pub fn announce(item: ItemId) {
    state().waiting.push_back(item);
}

/// Whether new popups may open.
pub fn allow(allowed: bool) {
    ALLOWED.store(allowed, Relaxed);
}

/// Whether a popup is being created or is open.
pub fn is_open() -> bool {
    OPEN.load(Relaxed)
}

/// Number of popups that have yet to open, and of frames in which a window was seen.
pub fn waiting() -> (usize, u64) {
    (state().waiting.len(), FRAMES.load(Relaxed))
}

/// Has to be called once before popups can open.
///
/// # Safety
/// `run` must be the address of the function that runs window steps, and `create` that of the one
/// that makes popups for a list of items.
pub unsafe fn install(run: u64, create: u64, observer: impl Fn(Event) + Send + Sync + 'static) -> Result<(), String> {
    // SAFETY: the caller vouches for the function.
    let create = unsafe { std::mem::transmute::<*const (), Create>(create as _) };
    let prepare = |original| {
        // SAFETY: the original has this signature, with one parameter less.
        let original = unsafe { std::mem::transmute::<*const (), Run>(original) };
        let observer = Box::new(observer);
        let _ = HOOK.set(Hook {
            original,
            create,
            observer,
        });
    };
    // SAFETY: as above.
    unsafe { hook::install(run, replacement as *const (), prepare) }
}

unsafe extern "system" fn replacement(step: u64, status: *mut u64, clock: *mut Clock, a4: u64) -> u64 {
    let Some(hook) = HOOK.get() else { return 0 };
    // SAFETY: the game passes a valid clock.
    let now = unsafe { clock.read() };
    // SAFETY: the game's own arguments.
    let result = unsafe { (hook.original)(step, status, clock, a4) };
    if !BUSY.swap(true, Relaxed) {
        FRAMES.fetch_add(1, Relaxed);
        // SAFETY: the original has just written the status.
        let running = is_running(unsafe { status.read() });
        let _ = catch_unwind(AssertUnwindSafe(|| hook.frame(step, running, now)));
        OPEN.store(state().open.is_some(), Relaxed);
        BUSY.store(false, Relaxed);
    }
    result
}

/// A status is a state and a value. While a step is running these are 1 and 0.
fn is_running(status: u64) -> bool {
    matches!((status as u32, (status >> 32) as u32), (1, 0) | (0, 1))
}

impl Hook {
    /// Runs after the window step `host`, on the game's thread.
    fn frame(&self, host: u64, running: bool, now: Clock) {
        let mut state = state();
        if state.open.is_none() && running && ALLOWED.load(Relaxed) && !state.waiting.is_empty() {
            let window = Process.ptr(host + WINDOW);
            let Some(parent) = window.and_then(|_| Process.ptr(host + PARENT)) else {
                return;
            };
            let Some(item) = state.waiting.pop_front() else { return };
            OPEN.store(true, Relaxed);
            let popup = self.create(parent, item);
            if popup == 0 {
                return (self.observer)(Event::Refused { item });
            }
            state.open = Some(Open { popup, host });
            (self.observer)(Event::Opened { item, parent });
        }
        let Some(open) = state.open.take_if(|open| open.host == host) else {
            return;
        };
        if !running {
            // The parent may be gone, and the popup's window with it, so leave the popup alone.
            return (self.observer)(Event::Lost);
        }
        let status = tick(open.popup, now);
        if is_running(status) {
            state.open = Some(open);
        } else {
            release(open.popup);
            (self.observer)(Event::Closed { status });
        }
    }

    fn create(&self, parent: u64, item: ItemId) -> u64 {
        let id = item.0;
        let first = &raw const id as u64;
        // A vector: its allocator, which is not used here, and its first, last and reserved end.
        let list = [0, first, first + 4, first + 4];
        let mut popup = 0;
        // SAFETY: `install`'s caller vouches for the function. The parent has an open window right now.
        unsafe { (self.create)(&mut popup, parent, &list) };
        popup
    }
}

fn tick(step: u64, mut now: Clock) -> u64 {
    let run = Process.ptr(step).and_then(|table| Process.ptr(table + RUN));
    let mut status = 0;
    if let Some(run) = run {
        // SAFETY: third function of a step that we hold a reference to.
        unsafe { std::mem::transmute::<*const (), Run>(run as _)(step, &mut status, &mut now, 0) };
    }
    status
}

/// Gives up the reference that creating the step gave us.
fn release(step: u64) {
    // SAFETY: we hold a reference, so the step still exists. The game counts atomically too.
    let left = unsafe { AtomicI32::from_ptr((step + REFERENCES) as *mut i32) }.fetch_sub(1, Relaxed) - 1;
    let destroy = Process.ptr(step).and_then(|table| Process.ptr(table));
    if let Some(destroy) = destroy.filter(|_| left == 0) {
        // SAFETY: first function of a step, for when nothing refers to it any more.
        unsafe { std::mem::transmute::<*const (), unsafe extern "system" fn(u64)>(destroy as _)(step) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUNNING: u64 = 1;
    const DONE: u64 = 2;
    static TICKS: AtomicU64 = AtomicU64::new(0);
    static DESTROYED: AtomicU64 = AtomicU64::new(0);
    static GIVEN_PARENT: AtomicU64 = AtomicU64::new(0);
    static HOST_STATUS: AtomicU64 = AtomicU64::new(RUNNING);
    static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());

    /// Runs both the host, for which `step` has a window, and the popup, for which it has none.
    #[inline(never)]
    unsafe extern "system" fn run(step: *const u64, status: *mut u64, clock: *mut Clock) -> *mut u64 {
        // SAFETY: only called with the arrays below.
        unsafe {
            assert_eq!((*clock).seconds, 16);
            (*clock).seconds = 0;
            let host = step.byte_add(WINDOW as usize).read() != 0;
            status.write(match host {
                true => HOST_STATUS.load(Relaxed),
                false if TICKS.fetch_add(1, Relaxed) % 3 == 2 => DONE,
                false => RUNNING,
            });
        }
        status
    }

    unsafe extern "system" fn destroy(step: u64) {
        DESTROYED.store(step, Relaxed);
    }

    unsafe extern "system" fn create(out: *mut u64, parent: u64, items: *const [u64; 4]) -> *mut u64 {
        GIVEN_PARENT.store(parent, Relaxed);
        // SAFETY: as above.
        unsafe {
            let [_, first, last, _] = items.read();
            assert_eq!(last - first, 4);
            let table = Box::leak(Box::new([destroy as *const () as u64, 0, run as *const () as u64]));
            let step = Box::leak(Box::new([0u64; 0x40]));
            step[0] = table.as_ptr() as u64;
            step[1] = 1;
            out.write(if (first as *const u32).read() == 404 {
                0
            } else {
                step.as_ptr() as u64
            });
        }
        out
    }

    #[test]
    fn a_popup_runs_along_with_its_host() {
        let run_window = std::hint::black_box(run as unsafe extern "system" fn(*const u64, *mut u64, *mut Clock) -> _);
        let mut host = [0u64; 0x40];
        let (window, parent) = ([7u64], [8u64]);
        host[WINDOW as usize / 8] = window.as_ptr() as u64;
        host[PARENT as usize / 8] = parent.as_ptr() as u64;
        let frame = || {
            let (mut status, mut clock) = (0, Clock { table: 0, seconds: 16 });
            // SAFETY: stand-ins with the layout that the hook expects.
            unsafe { run_window(host.as_ptr(), &mut status, &mut clock) };
        };
        let events = || std::mem::take(&mut *EVENTS.lock().unwrap());
        let opened = |id| Event::Opened {
            item: ItemId(id),
            parent: parent.as_ptr() as u64,
        };
        // SAFETY: as above.
        unsafe {
            install(run as *const () as u64, create as *const () as u64, |e| {
                EVENTS.lock().unwrap().push(e)
            })
            .unwrap();
        }

        announce(ItemId(5));
        frame();
        assert_eq!((events(), waiting().0), (vec![], 1), "not allowed yet");

        allow(true);
        announce(ItemId(404));
        announce(ItemId(6));
        frame();
        assert_eq!(events(), [opened(5)]);
        assert!(is_open());
        assert_eq!(GIVEN_PARENT.load(Relaxed), parent.as_ptr() as u64);
        frame();
        assert_eq!((events(), DESTROYED.load(Relaxed)), (vec![], 0));
        frame();
        assert_eq!(events(), [Event::Closed { status: DONE }]);
        assert_ne!(DESTROYED.swap(0, Relaxed), 0);
        assert!(!is_open());

        frame();
        assert_eq!(events(), [Event::Refused { item: ItemId(404) }]);
        frame();
        assert_eq!(events(), [opened(6)]);
        HOST_STATUS.store(DONE, Relaxed);
        frame();
        frame();
        assert_eq!((events(), DESTROYED.load(Relaxed)), (vec![Event::Lost], 0));
    }
}
