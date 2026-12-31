//! Finds the code that writes to an address, using the CPU's debug registers.
//!
//! Each thread has four data breakpoints. The CPU raises a single-step exception just
//! after a write to one, which a vectored handler records before letting the game go on.

use crate::module::GameModule;
use std::collections::HashSet;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::{CloseHandle, EXCEPTION_SINGLE_STEP, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, CONTEXT, CONTEXT_DEBUG_REGISTERS_AMD64, EXCEPTION_POINTERS, GetThreadContext,
    RtlLookupFunctionEntry, RtlVirtualUnwind, SetThreadContext, UNW_FLAG_NHANDLER,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, OpenThread, ResumeThread, SuspendThread, THREAD_GET_CONTEXT,
    THREAD_SET_CONTEXT, THREAD_SUSPEND_RESUME,
};

/// At most this many addresses can be watched; the fourth register stays free.
pub const SLOTS: usize = 3;
const FRAMES: usize = 12;
const RING: usize = 512;
/// A target written this often is not worth the exceptions it costs.
const HIT_LIMIT: usize = 5000;

const CONTINUE_EXECUTION: i32 = -1;
const CONTINUE_SEARCH: i32 = 0;

/// Filled by the handler, which must not lock or allocate: it can interrupt a thread anywhere.
struct Record {
    /// 1 + the watched slot, written last. Zero while empty.
    ready: AtomicUsize,
    code: [AtomicU64; FRAMES],
}

static RECORDS: [Record; RING] = [const {
    Record {
        ready: AtomicUsize::new(0),
        code: [const { AtomicU64::new(0) }; FRAMES],
    }
}; RING];
static HITS: AtomicUsize = AtomicUsize::new(0);
static GAME: OnceLock<(u64, u64)> = OnceLock::new();

/// One write: the watched slot, then the writing instruction's successor and its callers.
#[derive(Clone, Debug)]
pub struct Write {
    pub slot: usize,
    pub code: Vec<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target {
    pub addr: u64,
    /// 1 or 4 bytes; `addr` must be aligned to it.
    pub len: u8,
}

#[derive(Debug, Default)]
pub struct Tracer {
    targets: [Target; SLOTS],
    armed: HashSet<u32>,
    drained: usize,
    stopped: bool,
}

impl Tracer {
    pub fn new(module: &GameModule) -> Option<Self> {
        GAME.set((module.base, module.base + module.size)).ok()?;
        // SAFETY: `on_exception` has the right signature and lives as long as the DLL.
        let handler = unsafe { AddVectoredExceptionHandler(1, Some(on_exception)) };
        (!handler.is_null()).then(Self::default)
    }

    /// Watches `targets` on every thread but this one. Cheap when nothing has changed.
    /// Returns how many threads were set up and how many refused.
    pub fn arm(&mut self, targets: [Target; SLOTS]) -> (usize, usize) {
        if self.stopped {
            return (0, 0);
        }
        if targets != self.targets {
            self.targets = targets;
            self.armed.clear();
        }
        let threads = other_threads();
        self.armed.retain(|t| threads.contains(t));
        let (mut ok, mut failed) = (0, 0);
        for thread in threads {
            if self.armed.insert(thread) {
                if set_breakpoints(thread, &self.targets) {
                    ok += 1
                } else {
                    failed += 1
                }
            }
        }
        (ok, failed)
    }

    /// Writes seen since the last call. The flag is true once, if tracing had to stop
    /// because a target is written too often.
    pub fn drain(&mut self) -> (Vec<Write>, bool) {
        let mut out = Vec::new();
        // Skip whatever was overwritten before it could be read.
        self.drained = self.drained.max(HITS.load(Ordering::Acquire).saturating_sub(RING));
        while out.len() < RING {
            let record = &RECORDS[self.drained % RING];
            let ready = record.ready.swap(0, Ordering::Acquire);
            if ready == 0 {
                break;
            }
            let code = record
                .code
                .iter()
                .map(|c| c.load(Ordering::Relaxed))
                .take_while(|c| *c != 0)
                .collect();
            out.push(Write { slot: ready - 1, code });
            self.drained += 1;
        }
        let excessive = !self.stopped && HITS.load(Ordering::Relaxed) > HIT_LIMIT;
        if excessive {
            self.arm([Target::default(); SLOTS]);
            self.stopped = true;
        }
        (out, excessive)
    }
}

fn other_threads() -> HashSet<u32> {
    let mut out = HashSet::new();
    // SAFETY: plain calls with valid, correctly sized structures; the handle is closed once.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return out;
        }
        let (process, me) = (GetCurrentProcessId(), GetCurrentThreadId());
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..std::mem::zeroed()
        };
        let mut more = Thread32First(snapshot, &mut entry);
        while more != 0 {
            if entry.th32OwnerProcessID == process && entry.th32ThreadID != me {
                out.insert(entry.th32ThreadID);
            }
            more = Thread32Next(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    out
}

#[repr(C, align(16))]
struct Aligned(CONTEXT);

fn set_breakpoints(thread: u32, targets: &[Target; SLOTS]) -> bool {
    // SAFETY: `thread` is another thread of this process. It is suspended only for the two
    // context calls, and nothing in between allocates or takes a lock it might hold.
    unsafe {
        let handle = OpenThread(
            THREAD_GET_CONTEXT | THREAD_SET_CONTEXT | THREAD_SUSPEND_RESUME,
            0,
            thread,
        );
        if handle.is_null() {
            return false;
        }
        let mut context: Aligned = std::mem::zeroed();
        let c = &mut context.0;
        c.ContextFlags = CONTEXT_DEBUG_REGISTERS_AMD64;
        let mut ok = false;
        if SuspendThread(handle) != u32::MAX {
            if GetThreadContext(handle, c) != 0 {
                (c.Dr0, c.Dr1, c.Dr2) = (targets[0].addr, targets[1].addr, targets[2].addr);
                c.Dr6 = 0;
                c.Dr7 = control(targets);
                c.ContextFlags = CONTEXT_DEBUG_REGISTERS_AMD64;
                ok = SetThreadContext(handle, c) != 0;
            }
            ResumeThread(handle);
        }
        CloseHandle(handle);
        ok
    }
}

/// DR7: enable each used slot locally, breaking on writes of its length.
fn control(targets: &[Target; SLOTS]) -> u64 {
    targets
        .iter()
        .enumerate()
        .filter(|(_, t)| t.addr != 0)
        .fold(0, |dr7, (i, t)| {
            let length = u64::from(t.len - 1);
            dr7 | 1 << (i * 2) | (0b01 | length << 2) << (16 + i * 4)
        })
}

unsafe extern "system" fn on_exception(info: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: the system passes valid records, and the context is the interrupted thread's.
    unsafe {
        let (record, context) = (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord);
        let hit = context.Dr6 & ((1 << SLOTS) - 1);
        if record.ExceptionCode != EXCEPTION_SINGLE_STEP || hit == 0 {
            return CONTINUE_SEARCH;
        }
        context.Dr6 = 0;
        let n = HITS.fetch_add(1, Ordering::Relaxed);
        let slot = &RECORDS[n % RING];
        store_stack(context, &slot.code);
        slot.ready.store(1 + hit.trailing_zeros() as usize, Ordering::Release);
        CONTINUE_EXECUTION
    }
}

/// Unwinds from `context` for as long as the frames belong to the game.
unsafe fn store_stack(context: &CONTEXT, out: &[AtomicU64; FRAMES]) {
    let (start, end) = GAME.get().copied().unwrap_or_default();
    // SAFETY: a copy of the interrupted context, unwound with the system's own tables.
    unsafe {
        let mut frame = Aligned(std::ptr::read(context));
        let c = &mut frame.0;
        for (i, entry) in out.iter().enumerate() {
            // The writer itself may be outside the game, such as memcpy in a runtime DLL.
            let keep = c.Rip != 0 && (i == 0 || (start..end).contains(&c.Rip));
            entry.store(if keep { c.Rip } else { 0 }, Ordering::Relaxed);
            if !keep {
                return;
            }
            let mut base = 0;
            let function = RtlLookupFunctionEntry(c.Rip, &mut base, std::ptr::null_mut());
            if function.is_null() {
                c.Rip = *(c.Rsp as *const u64);
                c.Rsp += 8;
            } else {
                let (mut handler_data, mut establisher) = (std::ptr::null_mut(), 0);
                RtlVirtualUnwind(
                    UNW_FLAG_NHANDLER,
                    base,
                    c.Rip,
                    function,
                    c,
                    &mut handler_data,
                    &mut establisher,
                    std::ptr::null_mut(),
                );
            }
        }
    }
}
