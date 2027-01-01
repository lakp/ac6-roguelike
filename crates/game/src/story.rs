//! Starts the story anew, as the game does after an ending.
//!
//! After an ending, a command of the state machines calls a function that shows the results, clears the
//! story's progress and goes to the garage. That function is found through the code for the command.

use crate::capture::bounds;
use crate::module::GameModule;
use crate::process::Process;
use ac6rl_core::memory::Memory;
use ac6rl_core::pattern::{Pattern, relative_target};

/// `mov rcx, [rip + manager]`, `mov rcx, [rcx + 0x90]` and `call restart`.
const RESTART: &str = "48 8B 0D ?? ?? ?? ?? 48 8B 89 90 00 00 00 E8 ?? ?? ?? ?? E9";
/// `mov rcx, [rax + 0x90]` and `call results`. After that comes the code that opens the failure menu.
const RESULTS: &str = "48 8B 88 90 00 00 00 E8 ?? ?? ?? ?? E9";
/// In the manager: the object that both functions work on.
const FLOW: u64 = 0x90;

#[derive(Clone, Copy, Debug)]
pub struct Story {
    pub restart: u64,
    /// Address of the pointer to the manager.
    pub manager: u64,
}

impl Story {
    /// `handler` is the function that handles the state machines' commands.
    pub fn find(module: &GameModule, handler: u64) -> Result<Self, String> {
        let code = code(module, handler)?;
        let at = only(&code, RESTART)?;
        let to =
            |operand, end| relative_target(&code, at + operand, at + end).and_then(|o| handler.checked_add_signed(o));
        let restart = to(15, 19).filter(|f| module.is_code(*f));
        let manager = to(3, 7).filter(|m| module.contains(*m) && !module.is_code(*m));
        let (restart, manager) = restart.zip(manager).ok_or("the code for it leads nowhere")?;
        Ok(Self { restart, manager })
    }

    /// The object that the function works on, if the game has made it.
    pub fn flow(&self) -> Option<u64> {
        Process.ptr(Process.ptr(self.manager)? + FLOW)
    }

    /// Has the game start the story anew. Returns false if it is not ready for that.
    ///
    /// # Safety
    /// Only on the game's thread, while a save is loaded, and with what `find` returned.
    pub unsafe fn begin(&self) -> bool {
        let Some(flow) = self.flow() else { return false };
        // SAFETY: this is the right function, which the game calls in the same way.
        unsafe {
            let function = std::mem::transmute::<*const (), unsafe extern "system" fn(u64)>(self.restart as _);
            function(flow);
        }
        true
    }
}

/// The functions that show the results of a mission or open the failure menu, in this order.
pub fn results_and_menu(module: &GameModule, handler: u64) -> Vec<u64> {
    const CALLS: usize = 3;
    /// The menu's code ends here.
    const LENGTH: usize = 0x50;
    let Ok(code) = code(module, handler) else {
        return Vec::new();
    };
    let Ok(start) = only(&code, RESULTS) else {
        return Vec::new();
    };
    let calls = (start..code.len().saturating_sub(5).min(start + LENGTH)).filter(|i| code[*i] == 0xE8);
    let targets = calls.filter_map(|i| handler.checked_add_signed(relative_target(&code, i + 1, i + 5)?));
    let functions = targets.filter(|t| bounds(module, *t).is_some_and(|b| b.start == *t));
    functions.take(CALLS).collect()
}

fn code(module: &GameModule, handler: u64) -> Result<Vec<u8>, String> {
    let range = bounds(module, handler).ok_or("the code for commands is not known")?;
    let code = Process.bytes(range.start, (range.end - range.start) as usize);
    let code = code.filter(|_| range.start == handler);
    code.ok_or("the code for commands cannot be read".into())
}

fn only(code: &[u8], pattern: &str) -> Result<usize, String> {
    let pattern = Pattern::parse(pattern).ok_or("bad pattern")?;
    match pattern.find_all(code)[..] {
        [at] => Ok(at),
        ref all => Err(format!("{} places in the code for commands look like it", all.len())),
    }
}
