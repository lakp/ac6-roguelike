//! The DLL me3 loads.
#![cfg(windows)]

mod award;
mod death;
mod debug;
/// Records what the game does. The public build has an empty version of it, so that the rest works the same.
#[cfg_attr(not(feature = "diagnostics"), path = "no_diagnostics.rs")]
mod diagnostics;
mod dismiss;
mod game;
mod log;
mod photo;
mod rewards;
mod rules;
mod setup;
mod start;
mod wipe;

use ac6rl_core::config::{Config, Ini};
use std::ffi::c_void;
use std::io::ErrorKind;
use std::path::Path;
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;

const INI: &str = "ac6-roguelike.ini";

#[unsafe(no_mangle)]
extern "system" fn DllMain(_module: *mut c_void, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        // Only start a thread here: the loader lock is held, so nothing else is safe.
        let _ = std::thread::Builder::new().name("ac6-roguelike".into()).spawn(start);
    }
    1
}

fn start() {
    let Some(dir) = ac6rl_game::module::own_directory() else {
        return;
    };
    // They say whether there is a log, so what is wrong with them has to wait for it.
    let ini = settings(&dir.join(INI));
    log::open(&dir, ini.config.log);
    std::panic::set_hook(Box::new(|p| log!("PANIC: {p}")));

    let build = if cfg!(feature = "diagnostics") {
        ", developer build"
    } else {
        ""
    };
    log!("ac6-roguelike {}{build}", env!("CARGO_PKG_VERSION"));
    for problem in ini.problems {
        log!("WARNING: {problem}");
    }
    log!("{:?}", ini.config);
    rules::run(&ini.config);
}

/// Reads the settings. Repairs the file if it does not fit this version, for instance after an update.
fn settings(path: &Path) -> Ini {
    let mut ini = match std::fs::read(path) {
        Ok(bytes) => Ini::read(&String::from_utf8_lossy(&bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ini {
            problems: vec![format!("there is no {INI}")],
            ..Ini::read("")
        },
        Err(e) => Ini {
            config: Config::default(),
            problems: vec![format!("using default settings, could not read {INI}: {}", e.kind())],
            repaired: None,
        },
    };
    if let Some(text) = &ini.repaired {
        ini.problems.push(match std::fs::write(path, text) {
            Ok(()) => format!("{INI} was written anew, with the settings that were valid"),
            Err(e) => format!("could not repair {INI}: {}", e.kind()),
        });
    }
    ini
}
