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

use ac6rl_core::config::Config;
use std::ffi::c_void;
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
    // The settings say whether there is a log, so what is wrong with them has to wait for it.
    let (config, warnings) = match std::fs::read(dir.join(INI)) {
        Ok(bytes) => Config::parse(&String::from_utf8_lossy(&bytes)),
        Err(e) => {
            let warning = format!("using default settings, could not read {INI}: {}", e.kind());
            (Config::default(), vec![warning])
        }
    };
    log::open(&dir, config.log);
    std::panic::set_hook(Box::new(|p| log!("PANIC: {p}")));

    let build = if cfg!(feature = "diagnostics") {
        ", developer build"
    } else {
        ""
    };
    log!("ac6-roguelike {}{build}", env!("CARGO_PKG_VERSION"));
    for warning in warnings {
        log!("WARNING: {warning}");
    }
    log!("{config:?}");
    rules::run(&config);
}
