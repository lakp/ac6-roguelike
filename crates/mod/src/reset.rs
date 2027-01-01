//! Resets the player's parts once the next playthrough has begun. A small file next to the DLL
//! remembers that it is due, in case the player quits before it is done.

use crate::log;
use ac6rl_core::inventory::Inventory;
use ac6rl_core::reset::Pending;
use std::io::ErrorKind;
use std::sync::{Mutex, MutexGuard, PoisonError};

const FILE: &str = "ac6-roguelike.reset.txt";

/// What is to be reset, and whether that has begun.
static PENDING: Mutex<(Option<Pending>, bool)> = Mutex::new((None, false));

fn pending() -> MutexGuard<'static, (Option<Pending>, bool)> {
    PENDING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads what an earlier session left.
pub fn load() {
    let Some(text) = log::path(FILE).and_then(|path| std::fs::read_to_string(path).ok()) else {
        return;
    };
    let found = Pending::parse(&text);
    match &found {
        Some(_) => log!("RESET: one was not finished, it goes on when its save is loaded"),
        None => log!("ERROR: {FILE} makes no sense, it is ignored"),
    }
    *pending() = (found, false);
}

/// The player has reached an ending, and the next playthrough has just begun.
pub fn note(playthrough: i32, inventory: &Inventory) {
    let new = Pending::new(playthrough, inventory);
    let written = log::path(FILE)
        .ok_or(ErrorKind::NotFound.into())
        .and_then(|path| std::fs::write(path, new.to_text()));
    if let Err(e) = written {
        log!(
            "ERROR: {FILE} cannot be written, {}: do not quit before the reset",
            e.kind()
        );
    }
    *pending() = (Some(new), false);
}

/// Whether the parts of this save are still to be reset. The player is in the garage.
pub fn is_due(playthrough: i32, inventory: &Inventory) -> bool {
    let mut pending = pending();
    let due = pending.0.as_ref().is_some_and(|p| p.is_for(playthrough, inventory));
    pending.1 |= due;
    due
}

/// The player is at the title screen, and may load another save.
pub fn forget_save() {
    let mut pending = pending();
    pending.1 = false;
    if let Some(reset) = &mut pending.0 {
        reset.open = false;
    }
}

/// The parts were reset, for whatever reason.
pub fn finished() {
    let mut pending = pending();
    if !std::mem::take(&mut pending.1) {
        return;
    }
    pending.0 = None;
    let removed = log::path(FILE).map(std::fs::remove_file);
    log!("RESET: done, its file is removed: {}", matches!(removed, Some(Ok(()))));
}
