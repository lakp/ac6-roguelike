//! What the stand-in needs of Windows.

use std::ffi::{CStr, c_void};
use std::thread::sleep;
use std::time::Duration;

unsafe extern "system" {
    fn LoadLibraryA(name: *const u8) -> *mut c_void;
    fn VirtualProtect(at: *mut c_void, size: usize, protection: u32, old: *mut u32) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExA(
        ex: u32,
        class: *const u8,
        name: *const u8,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: *mut c_void,
        menu: *mut c_void,
        instance: *mut c_void,
        param: *mut c_void,
    ) -> *mut c_void;
    fn SetForegroundWindow(window: *mut c_void) -> i32;
    fn keybd_event(key: u8, scan: u8, flags: u32, extra: usize);
}

/// A visible, focused window, so that the DLL accepts key presses.
pub fn open_window() {
    const VISIBLE_POPUP: u32 = 0x9000_0000;
    let null = std::ptr::null_mut();
    unsafe {
        let window = CreateWindowExA(
            0,
            c"STATIC".as_ptr().cast(),
            c"game".as_ptr().cast(),
            VISIBLE_POPUP,
            0,
            0,
            200,
            200,
            null,
            null,
            null,
            null,
        );
        assert!(!window.is_null(), "no window; is a display available?");
        SetForegroundWindow(window);
    }
}

pub fn press(key: u8) {
    const UP: u32 = 2;
    unsafe {
        keybd_event(key, 0, 0, 0);
        sleep(Duration::from_millis(150));
        keybd_event(key, 0, UP, 0);
    }
}

/// Puts back the first bytes of a function.
pub fn undo_hook(function: *mut u8, original: &[u8; 8]) {
    const READ_WRITE_EXECUTE: u32 = 0x40;
    let mut old = 0;
    unsafe {
        assert_ne!(function.cast::<[u8; 8]>().read(), *original, "it was not replaced");
        assert_ne!(VirtualProtect(function.cast(), 8, READ_WRITE_EXECUTE, &mut old), 0);
        function.cast::<[u8; 8]>().write_volatile(*original);
        VirtualProtect(function.cast(), 8, old, &mut old);
    }
}

pub fn load_library(name: &CStr) {
    let library = unsafe { LoadLibraryA(name.as_ptr().cast()) };
    assert!(!library.is_null(), "{name:?} did not load");
}
