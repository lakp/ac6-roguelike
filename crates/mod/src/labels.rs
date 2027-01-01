//! Calls the pause menu's option to quit a mission what it does now, and learns what else the menus offer.

use crate::log;
use ac6rl_core::start::FIRST_MISSION;
use ac6rl_core::texts::{Key, Label};
use ac6rl_core::watch::{Muter, Verdict};
use ac6rl_game::texts;
use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

const RESET_RUN: &str = "RESET RUN";

/// Replaces the option's text while `row` tells of a mission other than the first. Giving that one up resets
/// nothing. `observer` gets to see the first few times that each text is looked up.
///
/// # Safety
/// `address` must be that of the game's function that looks up texts.
pub unsafe fn install(
    address: u64,
    row: impl Fn() -> Option<i32> + Send + Sync + 'static,
    observer: impl Fn(&Label) + Send + Sync + 'static,
) -> Result<(), String> {
    const LOGGED: u32 = 3;
    let muter = Mutex::new(Muter::new(LOGGED));
    let shown = move |label: &Label| {
        let row = row();
        let renamed = label.resets_run() && row != Some(FIRST_MISSION);
        // The arena may look up the same texts in another way.
        let what = (label.key, row.is_some_and(|row| row > 9000));
        let verdict = muter.lock().unwrap_or_else(PoisonError::into_inner).check(what);
        if verdict != Verdict::Skip {
            let (group, number) = label.key;
            let text = if renamed { RESET_RUN } else { &label.text };
            log!("TEXT {group}:{number} \"{text}\" looked up, mission row {row:?}");
            observer(label);
        }
        renamed
    };
    // SAFETY: the caller vouches for the function.
    unsafe { texts::install(address, RESET_RUN, Box::new(shown)) }
}

/// Goes through the game's texts, once. Returns those about leaving a mission.
///
/// # Safety
/// `repository` must be the game's `MsgRepository`, with its texts loaded.
pub unsafe fn find(repository: u64) -> Option<&'static BTreeMap<Key, Label>> {
    let started = std::time::Instant::now();
    // SAFETY: the caller vouches for it.
    let found = unsafe { texts::find(repository) }?;
    let labels = &found.labels;
    log!(
        "texts: {} of {} in groups {:?} are about leaving a mission, found in {} ms",
        labels.len(),
        found.count,
        found.groups,
        started.elapsed().as_millis()
    );
    for Label {
        key: (group, number),
        text,
    } in labels.values()
    {
        log!("  TEXT {group}:{number} \"{text}\"");
    }
    if !labels.values().any(Label::resets_run) {
        log!("WARNING: the option to quit a mission keeps its name, its text was not found. Is the game in English?");
    }
    Some(labels)
}
