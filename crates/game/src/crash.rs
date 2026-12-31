//! Reports faults in the game's code, which would otherwise end the process without a trace.

use crate::popup;
use crate::process::Process;
use ac6rl_core::memory::Memory;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
use windows_sys::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, EXCEPTION_POINTERS};

/// How many to report. Programs also cause faults that they expect and handle, so those that
/// happen while a popup is open are counted separately.
const REPORTS: u32 = 3;
const STACK_WORDS: usize = 0x100;

#[derive(Clone, Debug)]
pub struct Fault {
    /// The instruction, and the address it could not access.
    pub code: u64,
    pub data: u64,
    pub during_popup: bool,
    pub registers: [(&'static str, u64); 15],
    pub stack: Vec<u64>,
}

type Observer = Box<dyn Fn(Fault) + Send + Sync>;

static OBSERVER: OnceLock<Observer> = OnceLock::new();
static SEEN: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// Calls `observer` on the thread with the fault, before the game deals with it.
pub fn observe(observer: impl Fn(Fault) + Send + Sync + 'static) {
    if OBSERVER.set(Box::new(observer)).is_ok() {
        // SAFETY: the handler has the required signature and stays loaded.
        unsafe { AddVectoredExceptionHandler(0, Some(handler)) };
    }
}

unsafe extern "system" fn handler(exception: *mut EXCEPTION_POINTERS) -> i32 {
    const KEEP_LOOKING: i32 = 0;
    // SAFETY: the system passes valid records.
    let (record, c) = unsafe { (&*(*exception).ExceptionRecord, &*(*exception).ContextRecord) };
    let during_popup = popup::current().is_some();
    if record.ExceptionCode == EXCEPTION_ACCESS_VIOLATION
        && SEEN[usize::from(during_popup)].fetch_add(1, Relaxed) < REPORTS
        && let Some(observer) = OBSERVER.get()
    {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let stack = (0..STACK_WORDS as u64).map_while(|i| Process.u64(c.Rsp + 8 * i));
            observer(Fault {
                code: c.Rip,
                data: record.ExceptionInformation[1] as u64,
                during_popup,
                registers: [
                    ("rax", c.Rax),
                    ("rbx", c.Rbx),
                    ("rcx", c.Rcx),
                    ("rdx", c.Rdx),
                    ("rsi", c.Rsi),
                    ("rdi", c.Rdi),
                    ("rbp", c.Rbp),
                    ("r8", c.R8),
                    ("r9", c.R9),
                    ("r10", c.R10),
                    ("r11", c.R11),
                    ("r12", c.R12),
                    ("r13", c.R13),
                    ("r14", c.R14),
                    ("r15", c.R15),
                ],
                stack: stack.collect(),
            });
        }));
    }
    KEEP_LOOKING
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD};

    #[test]
    fn reports_access_violations_a_few_times() {
        static SEEN: Mutex<Vec<Fault>> = Mutex::new(Vec::new());
        observe(|f| SEEN.lock().unwrap().push(f));
        let stack = [11u64; STACK_WORDS];
        // SAFETY: both consist of numbers and pointers, for which zero is valid.
        let (mut record, mut context) = unsafe { std::mem::zeroed::<(EXCEPTION_RECORD, CONTEXT)>() };
        context.Rip = 0x1234;
        context.Rcx = 7;
        context.Rsp = stack.as_ptr() as u64;
        record.ExceptionInformation[1] = 0x10;
        let mut raise = |code| {
            record.ExceptionCode = code;
            let mut pointers = EXCEPTION_POINTERS {
                ExceptionRecord: &mut record,
                ContextRecord: &mut context,
            };
            // SAFETY: valid records.
            assert_eq!(unsafe { handler(&mut pointers) }, 0);
        };
        raise(1);
        assert!(SEEN.lock().unwrap().is_empty(), "not an access violation");
        for _ in 0..20 {
            raise(EXCEPTION_ACCESS_VIOLATION);
        }
        let seen = SEEN.lock().unwrap();
        assert!((REPORTS as usize..=2 * REPORTS as usize).contains(&seen.len()));
        assert_eq!(
            (seen[0].code, seen[0].data, seen[0].registers[2]),
            (0x1234, 0x10, ("rcx", 7))
        );
        assert_eq!(seen[0].stack, stack);
    }
}
