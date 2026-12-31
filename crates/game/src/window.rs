//! The game's window and keyboard.

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
};
use windows_sys::core::BOOL;

fn is_ours(window: HWND) -> bool {
    let mut pid = 0;
    // SAFETY: `pid` is valid for writes; a stale handle just fails.
    unsafe { GetWindowThreadProcessId(window, &mut pid) != 0 && pid == GetCurrentProcessId() }
}

/// Whether the game has a visible window yet.
pub fn exists() -> bool {
    unsafe extern "system" fn visit(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the address of the bool below, alive for the whole enumeration.
        unsafe {
            if is_ours(window) && IsWindowVisible(window) != 0 {
                *(found as *mut bool) = true;
                return 0;
            }
        }
        1
    }
    let mut found = false;
    // SAFETY: `visit` matches the expected signature and `found` outlives the call.
    unsafe { EnumWindows(Some(visit), &raw mut found as LPARAM) };
    found
}

/// Reports each press of one key once, and only while the game has focus.
#[derive(Debug)]
pub struct Hotkey {
    key: i32,
    down: bool,
}

impl Hotkey {
    pub const fn new(key: u16) -> Self {
        Self {
            key: key as i32,
            down: false,
        }
    }

    pub fn pressed(&mut self) -> bool {
        // SAFETY: no preconditions.
        let down = unsafe { GetAsyncKeyState(self.key) < 0 && is_ours(GetForegroundWindow()) };
        let pressed = down && !self.down;
        self.down = down;
        pressed
    }
}
