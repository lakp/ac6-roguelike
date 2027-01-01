//! Shows the game's large popup for a new part, as the results screen does.
//!
//! The popup is a step like those of the game's windows, and needs a parent to be drawn in. So it is
//! created with the same parent as the window that opened last, which is the one the player is
//! using, and runs right after that window, its host, until the player closes it.

use crate::game_thread::{self, CLOSED, Clock, Ran, Run, WINDOW, is_running};
use crate::process::Process;
use ac6rl_core::item::ItemId;
use ac6rl_core::memory::Memory;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// `Step** (Step** out, Parent*, const Vector* items)`: one popup for each item.
type Create = unsafe extern "system" fn(*mut u64, u64, *const [u64; 4]) -> u64;

/// In a step: its reference count.
const REFERENCES: u64 = 0x8;
/// In a step's table of functions.
const RUN: u64 = 0x10;
/// In a window's table of functions: closes it, with the status that its step will then have.
const CLOSE: u64 = 0xB8;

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
}

struct Popups {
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
}

#[derive(Debug)]
struct State {
    waiting: VecDeque<ItemId>,
    open: Option<Open>,
    opened: u64,
}

static STATE: Mutex<State> = Mutex::new(State {
    waiting: VecDeque::new(),
    open: None,
    opened: 0,
});
static ALLOWED: AtomicBool = AtomicBool::new(false);
/// Number of the popup that is open, and of the one to close, or 0.
static CURRENT: AtomicU64 = AtomicU64::new(0);
static UNWANTED: AtomicU64 = AtomicU64::new(0);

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

/// Number of the popup that is being created or is open.
pub fn current() -> Option<u64> {
    Some(CURRENT.load(Relaxed)).filter(|n| *n != 0)
}

/// Closes the popup with this number, unless it is closed already.
pub fn close(number: u64) {
    UNWANTED.store(number, Relaxed);
}

/// Number of popups that have yet to open.
pub fn waiting() -> usize {
    state().waiting.len()
}

/// Has to be called once before popups can open. They follow the windows of `game_thread`.
///
/// # Safety
/// `create` must be the address of the function that makes popups for a list of items.
pub unsafe fn install(create: u64, observer: impl Fn(Event) + Send + Sync + 'static) {
    // SAFETY: the caller vouches for the function.
    let create = unsafe { std::mem::transmute::<*const (), Create>(create as _) };
    let observer = Box::new(observer);
    let popups = Popups { create, observer };
    game_thread::follow(move |ran| {
        popups.frame(ran);
        CURRENT.store(state().open.as_ref().map_or(0, |o| o.number), Relaxed);
    });
}

impl Popups {
    /// Runs after each window's step, the host, on the game's thread.
    fn frame(&self, ran: &Ran) {
        let &Ran {
            step: host,
            parent,
            now,
            windows,
        } = ran;
        let mut state = state();
        let state = &mut *state;
        let ready = state.open.is_none() && ALLOWED.load(Relaxed) && windows.newest() == Some(host);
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
            });
            (self.observer)(Event::Opened { item, parent });
        }

        let Some(open) = &mut state.open else { return };
        let frame = windows.frame();
        if !windows.contains(open.host) {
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
        if !is_running(status) {
            release(open.popup);
            state.open = None;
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
    use crate::game_thread::{PARENT, RUNNING, Window, guard};
    use ac6rl_core::pause::Opening;

    const DONE: u64 = 2;
    /// Marks the steps of hosts, at a place that popups do not use here.
    const HOST: usize = 0x20;
    static TICKS: AtomicU64 = AtomicU64::new(0);
    static DESTROYED: AtomicU64 = AtomicU64::new(0);
    static CLOSED_WITH: AtomicU64 = AtomicU64::new(0);
    static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
    static WINDOWS: Mutex<Vec<u64>> = Mutex::new(Vec::new());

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
        let events = || std::mem::take(&mut *EVENTS.lock().unwrap());
        let opened = |id| Event::Opened {
            item: ItemId(id),
            parent: &raw const parent as u64,
        };
        assert!(!game_thread::run(Box::new(|| ())), "it would never run");
        // SAFETY: as above.
        unsafe {
            let opened = |w: Window| WINDOWS.lock().unwrap().push(w.step);
            game_thread::install(run as *const () as u64, opened).unwrap();
            assert!(game_thread::install(run as *const () as u64, opened).is_err());
            install(create as *const () as u64, |e| EVENTS.lock().unwrap().push(e));
        }
        let both = [&*first, &*second];

        assert!(game_thread::run(Box::new(|| announce(ItemId(5)))));
        assert_eq!(waiting(), 0, "jobs wait for a window");
        frame(&both);
        frame(&both);
        let windows = std::mem::take(&mut *WINDOWS.lock().unwrap());
        assert_eq!(windows, [first.as_ptr() as u64, second.as_ptr() as u64]);
        assert_eq!(events(), [], "not allowed yet");
        assert_eq!((waiting(), current()), (1, None));

        static AGAIN: AtomicU64 = AtomicU64::new(0);
        let again = || {
            game_thread::run(Box::new(|| _ = AGAIN.fetch_add(1, Relaxed)));
        };
        assert!(game_thread::run(Box::new(again)));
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
