//! Shows the game's large popup for a new part, as the results screen does.
//!
//! Every open menu window is a step that the game runs once per frame. The popup is such a step
//! too, and needs a parent to be drawn in. So it is created with the same parent as the window
//! that opened last, which is the one the player is using, and runs right after that window, its
//! host, until the player closes it.

use crate::hook;
use crate::process::Process;
use ac6rl_core::item::ItemId;
use ac6rl_core::memory::Memory;
use ac6rl_core::pause::Opening;
use ac6rl_core::windows::Windows;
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
/// In a window's table of functions: closes it, with the status that its step will then have.
const CLOSE: u64 = 0xB8;
/// The status with which the game closes windows by itself, also when one cannot be opened.
const CLOSED: u64 = 3;
/// The status while a step is not done.
const RUNNING: u64 = 1;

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
    /// The popup's parent has no other windows left.
    Lost,
    /// A window opened, which can be the popup's.
    Window {
        step: u64,
        window: u64,
        parent: u64,
    },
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
    parent: u64,
    /// The last frame in which the popup ran.
    frame: u64,
    number: u64,
    /// Whether its window was reported.
    seen: bool,
}

#[derive(Debug)]
struct State {
    waiting: VecDeque<ItemId>,
    windows: Windows,
    open: Option<Open>,
    opened: u64,
}

static HOOK: OnceLock<Hook> = OnceLock::new();
type Guard = Box<dyn Fn(u64) -> Opening + Send + Sync>;
static GUARD: OnceLock<Guard> = OnceLock::new();
static STATE: Mutex<State> = Mutex::new(State {
    waiting: VecDeque::new(),
    windows: Windows::new(),
    open: None,
    opened: 0,
});
/// Something to do on the game's thread.
pub type Job = Box<dyn FnOnce() + Send>;
static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());
static ALLOWED: AtomicBool = AtomicBool::new(false);
/// Number of the popup that is open, and of the one to close, or 0.
static CURRENT: AtomicU64 = AtomicU64::new(0);
static UNWANTED: AtomicU64 = AtomicU64::new(0);
/// Set while the hook does its own work, which can lead back to the hook.
static BUSY: AtomicBool = AtomicBool::new(false);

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

/// Runs `job` on the game's own thread, right after a window has run. There it cannot get in the way
/// of the game's own work. A job can add another, which then runs after the next window. Returns the job if windows are not being followed.
pub fn on_game_thread(job: Job) -> Result<(), Job> {
    if HOOK.get().is_none() {
        return Err(job);
    }
    JOBS.lock().unwrap_or_else(PoisonError::into_inner).push(job);
    Ok(())
}

/// Number of the popup that is being created or is open.
pub fn current() -> Option<u64> {
    Some(CURRENT.load(Relaxed)).filter(|n| *n != 0)
}

/// Closes the popup with this number, unless it is closed already.
pub fn close(number: u64) {
    UNWANTED.store(number, Relaxed);
}

/// Number of popups that have yet to open, and of frames in which a window was seen.
pub fn waiting() -> (usize, u64) {
    let state = state();
    (state.waiting.len(), state.windows.frame())
}

/// Has `guard` decide, on the game's thread, whether the window of a step may open. It gets the step's address.
/// Only the first guard counts.
pub fn guard(guard: impl Fn(u64) -> Opening + Send + Sync + 'static) {
    let _ = GUARD.set(Box::new(guard));
}

/// What the guard says about a step. Steps with an open window go on.
fn opening(step: u64) -> Opening {
    let guard = GUARD.get().filter(|_| Process.ptr(step + WINDOW).is_none());
    guard.map_or(Opening::Allow, |guard| {
        catch_unwind(AssertUnwindSafe(|| guard(step))).unwrap_or(Opening::Allow)
    })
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
        let _ = catch_unwind(AssertUnwindSafe(|| hook.frame(step, running, now)));
        CURRENT.store(state().open.as_ref().map_or(0, |o| o.number), Relaxed);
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
        let state = &mut *state;
        let window = Process.ptr(host + WINDOW).filter(|_| running);
        let parent = window.and_then(|_| Process.ptr(host + PARENT)).unwrap_or_default();
        if state.windows.ran(host, window.is_some()) {
            self.report(host, window, parent);
        }
        let ready = state.open.is_none() && ALLOWED.load(Relaxed) && state.windows.newest() == Some(host);
        if ready && parent != 0 {
            let Some(item) = state.waiting.pop_front() else { return };
            state.opened += 1;
            CURRENT.store(state.opened, Relaxed);
            let popup = self.create(parent, item);
            if popup == 0 {
                return (self.observer)(Event::Refused { item });
            }
            state.open = Some(Open {
                popup,
                host,
                parent,
                frame: 0,
                number: state.opened,
                seen: false,
            });
            (self.observer)(Event::Opened { item, parent });
        }

        let Some(open) = &mut state.open else { return };
        let frame = state.windows.frame();
        if !state.windows.contains(open.host) {
            const PATIENCE: u64 = 3;
            if parent == open.parent {
                open.host = host;
            } else if frame > open.frame + PATIENCE {
                // The parent may be gone, and the popup's window with it, so leave the popup alone.
                state.open = None;
                return (self.observer)(Event::Lost);
            }
        }
        if open.host != host {
            return;
        }
        open.frame = frame;
        if UNWANTED.swap(0, Relaxed) == open.number {
            close_window(open.popup);
        }
        let status = tick(open.popup, now);
        if is_running(status) {
            let window = Process.ptr(open.popup + WINDOW);
            if window.is_some() && !std::mem::replace(&mut open.seen, true) {
                self.report(open.popup, window, open.parent);
            }
        } else {
            release(open.popup);
            state.open = None;
            (self.observer)(Event::Closed { status });
        }
    }

    fn report(&self, step: u64, window: Option<u64>, parent: u64) {
        let window = window.unwrap_or_default();
        (self.observer)(Event::Window { step, window, parent });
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

/// Asks a step's window to close, which the step notices when it runs.
fn close_window(step: u64) {
    let window = Process.ptr(step + WINDOW);
    let close = window.and_then(|w| Process.ptr(Process.ptr(w)? + CLOSE));
    if let Some((window, close)) = window.zip(close) {
        // SAFETY: the game's own way to close a window, which the step keeps alive.
        unsafe { std::mem::transmute::<*const (), unsafe extern "system" fn(u64, u64)>(close as _)(window, CLOSED) };
    }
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

    const DONE: u64 = 2;
    /// Marks the steps of hosts, at a place that popups do not use here.
    const HOST: usize = 0x20;
    static TICKS: AtomicU64 = AtomicU64::new(0);
    static DESTROYED: AtomicU64 = AtomicU64::new(0);
    static CLOSED_WITH: AtomicU64 = AtomicU64::new(0);
    static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());

    /// Runs hosts, which stay open, and popups, which close in their third frame or when told to.
    #[inline(never)]
    unsafe extern "system" fn run(step: *const u64, status: *mut u64, clock: *mut Clock) -> *mut u64 {
        // SAFETY: only called with the arrays below.
        unsafe {
            assert_eq!((*clock).seconds, 16);
            (*clock).seconds = 0;
            status.write(match step.add(HOST).read() {
                0 if CLOSED_WITH.load(Relaxed) != 0 => CLOSED_WITH.swap(0, Relaxed),
                0 if TICKS.fetch_add(1, Relaxed) % 3 == 2 => DONE,
                _ => RUNNING,
            });
        }
        status
    }

    unsafe extern "system" fn destroy(step: u64) {
        DESTROYED.store(step, Relaxed);
    }

    unsafe extern "system" fn close_with(_window: u64, status: u64) {
        CLOSED_WITH.store(status, Relaxed);
    }

    unsafe extern "system" fn create(out: *mut u64, _parent: u64, items: *const [u64; 4]) -> *mut u64 {
        // SAFETY: as above.
        unsafe {
            let [_, first, last, _] = items.read();
            assert_eq!(last - first, 4);
            let step_table = [destroy as *const () as u64, 0, run as *const () as u64];
            let window = [Box::leak(Box::new([close_with as *const () as u64; 24])).as_ptr() as u64];
            let step = Box::leak(Box::new([0u64; 0x40]));
            step[0] = Box::leak(Box::new(step_table)).as_ptr() as u64;
            step[1] = 1;
            step[WINDOW as usize / 8] = Box::leak(Box::new(window)).as_ptr() as u64;
            out.write(if (first as *const u32).read() == 404 {
                0
            } else {
                step.as_ptr() as u64
            });
        }
        out
    }

    fn host(parent: &u64) -> Box<[u64; 0x40]> {
        let mut step = Box::new([0u64; 0x40]);
        step[HOST] = 1;
        step[WINDOW as usize / 8] = parent as *const u64 as u64;
        step[PARENT as usize / 8] = parent as *const u64 as u64;
        step
    }

    #[test]
    fn a_popup_belongs_to_the_newest_window() {
        let run_window = std::hint::black_box(run as unsafe extern "system" fn(*const u64, *mut u64, *mut Clock) -> _);
        let (background, parent) = (7u64, 8u64);
        let (first, second, third) = (host(&background), host(&parent), host(&parent));
        let frame = |hosts: &[&[u64; 0x40]]| {
            for host in hosts {
                let (mut status, mut clock) = (0, Clock { table: 0, seconds: 16 });
                // SAFETY: stand-ins with the layout that the hook expects.
                unsafe { run_window(host.as_ptr(), &mut status, &mut clock) };
            }
        };
        let all_events = || std::mem::take(&mut *EVENTS.lock().unwrap());
        let events = || {
            let mut events = all_events();
            events.retain(|e| !matches!(e, Event::Window { .. }));
            events
        };
        let opened = |id| Event::Opened {
            item: ItemId(id),
            parent: &raw const parent as u64,
        };
        assert!(on_game_thread(Box::new(|| ())).is_err(), "it would never run");
        // SAFETY: as above.
        unsafe {
            install(run as *const () as u64, create as *const () as u64, |e| {
                EVENTS.lock().unwrap().push(e)
            })
            .unwrap();
        }
        let both = [&*first, &*second];

        assert!(on_game_thread(Box::new(|| announce(ItemId(5)))).is_ok());
        assert_eq!(waiting().0, 0, "jobs wait for a window");
        frame(&both);
        frame(&both);
        let windows: Vec<_> = all_events()
            .into_iter()
            .map(|e| match e {
                Event::Window { step, .. } => step,
                other => panic!("not allowed yet: {other:?}"),
            })
            .collect();
        assert_eq!(windows, [first.as_ptr() as u64, second.as_ptr() as u64]);
        assert_eq!((waiting().0, current()), (1, None));

        static AGAIN: AtomicU64 = AtomicU64::new(0);
        let again = || {
            let _ = on_game_thread(Box::new(|| _ = AGAIN.fetch_add(1, Relaxed)));
        };
        assert!(on_game_thread(Box::new(again)).is_ok());
        frame(&both);
        assert_eq!(AGAIN.load(Relaxed), 1, "a job can add another");

        allow(true);
        announce(ItemId(404));
        announce(ItemId(6));
        frame(&both);
        assert_eq!((events(), current()), (vec![opened(5)], Some(1)));
        frame(&both);
        assert_eq!((events(), DESTROYED.load(Relaxed)), (vec![], 0));
        frame(&both);
        assert_eq!(events(), [Event::Closed { status: DONE }]);
        assert_ne!(DESTROYED.swap(0, Relaxed), 0);
        assert_eq!(current(), None);

        frame(&both);
        assert_eq!(events(), [Event::Refused { item: ItemId(404) }]);
        frame(&both);
        assert_eq!((events(), current()), (vec![opened(6)], Some(3)));
        close(1);
        frame(&both);
        assert_eq!(events(), [], "that was another popup");
        close(3);
        frame(&both);
        assert_eq!(events(), [Event::Closed { status: CLOSED }]);

        // The host gives way to another window with the same parent, and then there is none.
        TICKS.store(0, Relaxed);
        DESTROYED.store(0, Relaxed);
        announce(ItemId(7));
        frame(&both);
        assert_eq!(events(), [opened(7)]);
        let next = [&*first, &*third];
        frame(&next);
        assert_eq!(TICKS.load(Relaxed), 1, "the old host may still run");
        frame(&next);
        assert_eq!((events(), TICKS.load(Relaxed)), (vec![], 2));
        for _ in 0..8 {
            frame(&[&first]);
        }
        assert_eq!((events(), DESTROYED.load(Relaxed)), (vec![Event::Lost], 0));

        // A guard is asked only about steps that have no window yet.
        static ANSWER: Mutex<Opening> = Mutex::new(Opening::Refuse);
        guard(|_| *ANSWER.lock().unwrap());
        let status_of = |host: &[u64; 0x40]| {
            let (mut status, mut clock) = (0, Clock { table: 0, seconds: 16 });
            // SAFETY: as above.
            unsafe { run_window(host.as_ptr(), &mut status, &mut clock) };
            (status, clock.seconds)
        };
        let mut closed = host(&parent);
        closed[WINDOW as usize / 8] = 0;
        assert_eq!(status_of(&first), (RUNNING, 0), "it is open already");
        assert_eq!(status_of(&closed), (CLOSED, 16), "the game's function did not run");
        *ANSWER.lock().unwrap() = Opening::Wait;
        assert_eq!(status_of(&closed), (RUNNING, 16));
        *ANSWER.lock().unwrap() = Opening::Allow;
        assert_eq!(status_of(&closed), (RUNNING, 0));
    }
}
