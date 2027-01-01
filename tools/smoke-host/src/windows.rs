//! The stand-in's menu windows: a thread that runs the step of one window in each frame, as the game's own thread does.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::time::Duration;

const WINDOW: usize = 0x130 / 8;
const NAME: usize = 0x60 / 8;
const RUNNING: u64 = 1;

// extern "system" fn(step, status: *mut u64, clock): runs a window for one frame. This window stays open, and only
// the instructions that the pattern has are the game's.
std::arch::global_asm!(
    ".p2align 4",
    ".globl run_window",
    ".seh_proc run_window",
    "run_window:",
    "mov [rsp + 0x18], r8",
    ".byte 0x55", // push rbp
    ".seh_pushreg rbp",
    "push rbx",
    ".seh_pushreg rbx",
    "push rsi",
    ".seh_pushreg rsi",
    "push rdi",
    ".seh_pushreg rdi",
    "push r12",
    ".seh_pushreg r12",
    "push r14",
    ".seh_pushreg r14",
    "push r15",
    ".seh_pushreg r15",
    ".byte 0x48, 0x8B, 0xEC", // mov rbp, rsp
    "sub rsp, 0x50",
    ".seh_stackalloc 0x50",
    ".seh_endprologue",
    "mov qword ptr [rbp - 0x30], -2",
    ".byte 0x49, 0x8B, 0xF0, 0x4C, 0x8B, 0xE2, 0x48, 0x8B, 0xF9", // save arguments
    ".byte 0x48, 0x83, 0xB9, 0x30, 1, 0, 0, 0",                   // cmp qword ptr [rcx + 0x130], 0
    ".byte 0x0F, 0x85, 0, 0, 0, 0",                               // unused branch
    ".byte 0x48, 0x83, 0xB9, 0xA8, 0, 0, 0, 0",                   // cmp qword ptr [rcx + 0xa8], 0
    "mov qword ptr [r12], {running}",
    "mov rax, r12",
    "add rsp, 0x50",
    "pop r15",
    "pop r14",
    "pop r12",
    "pop rdi",
    "pop rsi",
    "pop rbx",
    "pop rbp",
    "ret",
    ".seh_endproc",
    running = const RUNNING,
);

unsafe extern "system" {
    fn run_window(step: *const u64, status: *mut u64, clock: *mut [u64; 2]) -> *mut u64;
}

unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}

static THREAD: AtomicU32 = AtomicU32::new(0);
/// The step whose window is open.
static OPEN: AtomicU64 = AtomicU64::new(0);
static STOP: AtomicBool = AtomicBool::new(false);

/// Opens a window with this name in place of the one before. The first one starts the thread. Nothing is the parent of
/// a window here, so that no popup can open.
pub fn open(name: &str) {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let step = Box::leak(Box::new([0u64; 0x40]));
    step[NAME] = name.leak().as_ptr() as u64;
    step[WINDOW] = Box::leak(Box::new([0u64; 4])).as_ptr() as u64;
    if OPEN.swap(step.as_ptr() as u64, SeqCst) == 0 {
        std::thread::spawn(run);
    }
}

pub fn close() {
    STOP.store(true, SeqCst);
}

/// Whether this is the thread that runs the windows.
pub fn is_game_thread() -> bool {
    unsafe { GetCurrentThreadId() == THREAD.load(SeqCst) }
}

fn run() {
    THREAD.store(unsafe { GetCurrentThreadId() }, SeqCst);
    while !STOP.load(SeqCst) {
        let (mut status, mut clock) = (0, [0, 16]);
        unsafe { run_window(OPEN.load(SeqCst) as *const u64, &mut status, &mut clock) };
        assert_eq!(status, RUNNING, "the hook must leave the window open");
        std::thread::sleep(Duration::from_millis(10));
    }
}
