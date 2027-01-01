//! Logs calls to the game's functions.

use super::code::{SharedSaver, trace_saver};
use super::{UNMUTE, describe};
use crate::game::Game;
use crate::log;
use ac6rl_core::memory::Memory;
use ac6rl_core::watch::{Muter, Verdict};
use ac6rl_game::calls::{self, Call, Layer};
use ac6rl_game::crash::{self, Fault};
use ac6rl_game::health::Hit;
use ac6rl_game::locate::{ADD_FROM_CHEST, ADD_ITEM, ANNOUNCE_ITEM, CREATE_STEP, NEW_ENTRY, REQUEST_MENU};
use ac6rl_game::menu::{self, Step};
use ac6rl_game::module::GameModule;
use ac6rl_game::process::Process;
use ac6rl_game::trace;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex, PoisonError};

pub fn install(game: &Game, code: &SharedSaver) {
    let module = &game.module;
    match game.function(CREATE_STEP) {
        Some(function) => match observe_steps(module, function, code) {
            Ok(()) => log!("{CREATE_STEP} hook: installed"),
            Err(e) => log!("{CREATE_STEP} hook: failed, {e}"),
        },
        None => log!("{CREATE_STEP} hook: skipped, the function was not found with certainty"),
    }
    let (owner, saver) = (module.clone(), Arc::clone(code));
    crash::observe(move |fault| log_fault(&owner, &saver, &fault));
    for (name, layer) in [
        (ADD_ITEM, Layer::AddItem),
        (ANNOUNCE_ITEM, Layer::AddItemAnnounced),
        (ADD_FROM_CHEST, Layer::AddFromChest),
        (NEW_ENTRY, Layer::NewEntry),
    ] {
        let Some(target) = game.function(name) else {
            log!("{name} hook: skipped, the function was not found with certainty");
            continue;
        };
        let (owner, code) = (module.clone(), Arc::clone(code));
        let observer = move |call: Call| log_call(&owner, &code, name, &call);
        // SAFETY: the pattern identified exactly one place, inside the game's code.
        match unsafe { calls::observe(layer, target, observer) } {
            Ok(()) => log!("{name} hook: installed"),
            Err(e) => log!("{name} hook: failed, {e}"),
        }
    }
    observe_requests(game, code);
}

/// Records who asks for menus. For the pause menu, that should lead to where the game checks its button.
fn observe_requests(game: &Game, code: &SharedSaver) {
    const MOST: u32 = 60;
    /// Where it is on 1.09.1, in case other functions look the same.
    const REQUEST_MENU_AT: u64 = 0xD8_35B0;
    let Some(function) = game.known(REQUEST_MENU, REQUEST_MENU_AT) else {
        log!("{REQUEST_MENU} hook: skipped, the function was not found with certainty");
        return;
    };
    let record = trace_saver(&game.module, code, "MENU asked for by");
    let seen = Mutex::new((Muter::new(1), 0));
    let observer = move |_: [u64; 4], callers: Vec<u64>| {
        let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
        if seen.1 < MOST && seen.0.check(callers.clone()) != Verdict::Skip {
            seen.1 += 1;
            record(callers);
        }
    };
    // SAFETY: the pattern identified one place, inside the game's code, and the function has five parameters.
    match unsafe { trace::observe::<1>(function, Box::new(observer)) } {
        Ok(()) => log!("{REQUEST_MENU} hook: installed"),
        Err(e) => log!("{REQUEST_MENU} hook: failed, {e}"),
    }
}

/// Logs each kind of menu step a few times, and saves the code that creates and runs it.
fn observe_steps(module: &GameModule, function: u64, code: &SharedSaver) -> Result<(), String> {
    const LOGGED: u32 = 6;
    let (game, code) = (module.clone(), Arc::clone(code));
    let (steps, new_steps) = std::sync::mpsc::channel::<Step>();
    // On another thread, because following the code takes too long for the game's own.
    std::thread::spawn(move || {
        let mut muter = Muter::new(LOGGED);
        for s in new_steps {
            if UNMUTE[2].swap(false, Relaxed) {
                muter.reset();
            }
            let verdict = muter.check(s.creator);
            if verdict == Verdict::Skip {
                continue;
            }
            let held: Vec<_> = s.held.iter().map(|v| describe(&game, *v)).collect();
            log!(
                "MENU step {} made by +{:#x} from [{}]{}",
                describe(&game, s.step),
                game.rva(s.creator),
                held.join(", "),
                if verdict == Verdict::LogLast {
                    " (muted from now on)"
                } else {
                    ""
                }
            );
            let mut code = code.lock().unwrap_or_else(PoisonError::into_inner);
            code.save(&game, s.creator, 2);
            // The function that runs a step is the third in its table.
            if let Some(run) = Process.ptr(s.step).and_then(|table| Process.ptr(table + 0x10)) {
                code.save(&game, run, 1);
            }
        }
    });
    // SAFETY: the pattern identified exactly one place, inside the game's code.
    unsafe { menu::observe(function, move |s| drop(steps.send(s))) }
}

/// Logs a call, and saves the code of the functions it came through if possible.
fn log_call(game: &GameModule, code: &SharedSaver, name: &str, call: &Call) {
    let callers: Vec<_> = call
        .callers
        .iter()
        .copied()
        .filter(|c| game.contains(*c))
        .take(10)
        .collect();
    let trace: Vec<_> = callers.iter().map(|c| format!("+{:#x}", game.rva(*c))).collect();
    let item = call.item.map(|i| format!(" {i}")).unwrap_or_default();
    log!("CALL {name}{item} x{} from {}", call.quantity, trace.join(" < "));

    // This is the game's thread, so do not wait while other code is being saved.
    if let Ok(mut code) = code.try_lock() {
        for caller in callers {
            code.save(game, caller, 0);
        }
    }
}

/// Logs a fault in the game's code, and saves the code around it.
fn log_fault(game: &GameModule, code: &SharedSaver, fault: &Fault) {
    let place = |a: u64| match game.contains(a) {
        true => format!("+{:#x}", game.rva(a)),
        false => format!("{a:x}"),
    };
    log!(
        "FAULT at {} accessing {:x}, {}",
        place(fault.code),
        fault.data,
        if fault.during_popup {
            "with a popup open"
        } else {
            "which may be harmless"
        }
    );
    let registers: Vec<_> = fault
        .registers
        .iter()
        .map(|(n, v)| format!("{n}={}", describe(game, *v)))
        .collect();
    log!("  {}", registers.join(", "));
    let callers: Vec<_> = fault
        .stack
        .iter()
        .copied()
        .filter(|a| game.is_code(*a))
        .take(24)
        .collect();
    log!(
        "  stack: {}",
        callers.iter().map(|c| place(*c)).collect::<Vec<_>>().join(" < ")
    );
    if let Ok(mut code) = code.try_lock() {
        for at in std::iter::once(fault.code).chain(callers).filter(|a| game.is_code(*a)) {
            code.save(game, at, 0);
        }
    }
}

/// Logs the first few uses of each command of the state machines.
pub fn commands() -> impl Fn(i32, &dyn Fn() -> Vec<Option<i32>>) + Send + Sync + use<> {
    const LOGGED: u32 = 12;
    let muter = Mutex::new(Muter::new(LOGGED));
    move |number, values| {
        let mut muter = muter.lock().unwrap_or_else(PoisonError::into_inner);
        if UNMUTE[0].swap(false, Relaxed) {
            muter.reset();
        }
        let last = match muter.check(number) {
            Verdict::Skip => return,
            Verdict::Log => "",
            Verdict::LogLast => " (muted from now on)",
        };
        drop(muter);
        let text = |v: Option<i32>| v.map_or("?".into(), |v| v.to_string());
        let values: Vec<_> = values().into_iter().map(text).collect();
        log!("COMMAND {number} [{}]{last}", values.join(", "));
    }
}

/// Logs the first hits on each target.
pub fn hits() -> impl Fn(Hit) + Send + Sync {
    let muter = Mutex::new(Muter::new(4));
    move |h| {
        let verdict = muter.lock().map(|mut m| m.check(h.health));
        if !matches!(verdict, Ok(Verdict::Skip)) {
            log!(
                "F3: hit {:x}: AP {} -> {}, normally {}",
                h.health,
                h.before,
                h.after,
                h.normal
            );
        }
    }
}
