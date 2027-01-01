//! `ac6-roguelike.log`, next to the DLL. The previous session's log is kept once.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

static LOG: OnceLock<(Instant, Mutex<File>)> = OnceLock::new();
static DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn open(dir: &Path) {
    let _ = DIR.set(dir.into());
    let path = dir.join("ac6-roguelike.log");
    let _ = std::fs::rename(&path, dir.join("ac6-roguelike.previous.log"));
    if let Ok(file) = File::create(path) {
        let _ = LOG.set((Instant::now(), Mutex::new(file)));
    }
}

/// Creates a separate, empty file next to the log.
pub fn side_file(name: &str) -> std::io::Result<File> {
    File::create(path(name).ok_or(std::io::ErrorKind::NotFound)?)
}

/// Where a file next to the log is, or is to be.
pub fn path(name: &str) -> Option<PathBuf> {
    Some(DIR.get()?.join(name))
}

/// Writes one line straight to disk, so nothing is lost if the game crashes.
pub fn write(args: std::fmt::Arguments<'_>) {
    if let Some((start, file)) = LOG.get() {
        let line = format!("[{:9.3}] {args}\n", start.elapsed().as_secs_f64());
        let _ = file
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .write_all(line.as_bytes());
    }
}

#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => { $crate::log::write(format_args!($($arg)*)) };
}
