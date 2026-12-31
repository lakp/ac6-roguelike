//! The game's window, and the player's keyboard, mouse and controller.

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON, VK_RETURN, VK_SPACE,
};
use windows_sys::Win32::UI::Input::XboxController::{
    XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_START, XINPUT_STATE, XInputGetState,
};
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

fn has_focus() -> bool {
    // SAFETY: no preconditions.
    is_ours(unsafe { GetForegroundWindow() })
}

fn is_down(key: i32) -> bool {
    // SAFETY: no preconditions.
    unsafe { GetAsyncKeyState(key) < 0 }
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
        let down = is_down(self.key) && has_focus();
        let pressed = down && !self.down;
        self.down = down;
        pressed
    }
}

/// Reports presses of the buttons that players confirm or close things with.
#[derive(Debug, Default)]
pub struct AnyButton {
    down: bool,
}

impl AnyButton {
    pub fn pressed(&mut self) -> bool {
        const KEYS: [u16; 5] = [VK_RETURN, VK_SPACE, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON];
        let down = has_focus() && (KEYS.iter().any(|k| is_down(i32::from(*k))) || controller_button());
        let pressed = down && !self.down;
        self.down = down;
        pressed
    }
}

fn controller_button() -> bool {
    const BUTTONS: u16 = XINPUT_GAMEPAD_A | XINPUT_GAMEPAD_B | XINPUT_GAMEPAD_START;
    (0..4).any(|user| {
        let mut state = XINPUT_STATE::default();
        // SAFETY: `state` is valid for writes. It stays zero if there is no such controller.
        unsafe { XInputGetState(user, &mut state) == 0 && state.Gamepad.wButtons & BUTTONS != 0 }
    })
}
