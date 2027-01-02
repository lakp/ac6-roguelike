//! Stands in for the game: contains code matching the DLL's patterns and builds the
//! structures they lead to, then loads the DLL and changes things for it to notice.

#[cfg(windows)]
mod code;
#[cfg(windows)]
mod game;
#[cfg(windows)]
mod scenario;
#[cfg(windows)]
mod win32;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
fn main() {
    scenario::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only; run tools/smoke-test.sh");
}
