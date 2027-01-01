//! Ends a run: the story starts anew, as after an ending, and the count of playthroughs is put back.

use crate::log;
use ac6rl_core::memory::Memory;
use ac6rl_core::reset::{Progress, Restart};
use ac6rl_core::start::{FIRST_MISSION, playthrough};
use ac6rl_game::popup;
use ac6rl_game::process::Process;
use ac6rl_game::story::Story;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

/// What it takes: the game's function, and the address of the pointer to `GameDataMan`.
static STORY: OnceLock<(Story, u64)> = OnceLock::new();
static RUNNING: Mutex<Option<Restart>> = Mutex::new(None);
/// Whether the one under way was asked for a second time.
static RETRIED: AtomicBool = AtomicBool::new(false);

/// The command that shows the results of a mission, or with 1 as its first value the failure menu.
const RESULTS: i32 = 225;

fn current() -> MutexGuard<'static, Option<Restart>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn prepare(story: Story, game_data: u64) {
    let _ = STORY.set((story, game_data));
}

/// The object that decides what follows a mission.
#[cfg(feature = "diagnostics")]
pub fn flow() -> Option<u64> {
    STORY.get()?.0.flow()
}

/// Ends the run if this command of a mission's state machine would open the failure menu. Returns
/// whether the game is to run the command. `row` tells the current mission's row in `MissionParam`.
/// Only on the game's thread.
pub fn check_command(number: i32, values: &dyn Fn() -> Vec<Option<i32>>, row: impl FnOnce() -> Option<i32>) -> bool {
    if number != RESULTS || values().first() != Some(&Some(1)) {
        return true;
    }
    match row() {
        // The story would go on after it.
        Some(FIRST_MISSION) => {
            log!("DEATH: the first mission was lost, it can be tried again");
            true
        }
        Some(row) => !begin(&format!("mission {row} was lost")),
        None => {
            log!("ERROR: a mission was lost, but the story stays, its row is not known");
            true
        }
    }
}

/// Asks for a restart again, once, if it should have come by now and did not, as the count of playthroughs shows.
/// This time the results may open, in case the game cannot go on without them. Returns whether it did. Only on the game's thread.
pub fn retry() -> bool {
    let count = STORY.get().and_then(|(_, game_data)| Process.ptr(*game_data));
    let count = count.and_then(|g| playthrough(&Process, g));
    let mut running = current();
    if running.is_none_or(|r| count != Some(r.playthrough)) || RETRIED.swap(true, Relaxed) {
        return false;
    }
    *running = None;
    drop(running);
    start("the story did not begin again when it should have")
}

/// Starts the story anew, unless that is under way. Returns whether it is now. Only on the game's
/// thread.
pub fn begin(why: &str) -> bool {
    if running() {
        return true;
    }
    RETRIED.store(false, Relaxed);
    start(why)
}

fn start(why: &str) -> bool {
    let Some((story, game_data)) = STORY.get() else {
        log!("ERROR: {why}, but the story stays, the function for that was not found");
        return false;
    };
    let Some(count) = Process.ptr(*game_data).and_then(|g| playthrough(&Process, g)) else {
        log!("ERROR: {why}, but the story stays, the count of playthroughs cannot be read");
        return false;
    };
    log!("DEATH: {why} in playthrough {}, the story begins again", count + 1);
    *current() = Some(Restart::new(count, Instant::now()));
    // SAFETY: the caller vouches for the thread, and the count is that of a save.
    let begun = unsafe { story.begin() };
    if !begun {
        log!("ERROR: the story stays, the game is not ready");
        *current() = None;
    }
    begun
}

pub fn running() -> bool {
    current().is_some()
}

/// Whether the results are to stay closed: a death has none, and gives no COAM.
pub fn hides_results() -> bool {
    running() && !RETRIED.load(Relaxed)
}

/// Follows a restart. Returns the count to put back once the player has arrived in the garage.
pub fn update(row: i32, playthrough: i32) -> Option<i32> {
    let mut running = current();
    let restart = running.as_mut()?;
    match restart.update(row, playthrough, Instant::now()) {
        Progress::Waiting => None,
        // The player may still be looking at the results.
        Progress::Stuck if RETRIED.load(Relaxed) => None,
        Progress::Stuck => {
            log!("ERROR: the mission goes on, trying again with its results");
            let retry = || {
                retry();
            };
            if popup::on_game_thread(Box::new(retry)).is_err() {
                log!("ERROR: the game's thread cannot be used");
            }
            None
        }
        Progress::Arrived => running.take().map(|r| r.playthrough),
        Progress::Failed => {
            log!("ERROR: the story did not begin again, row {row}, playthrough count {playthrough}");
            *running = None;
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

    static CALLED_WITH: AtomicU64 = AtomicU64::new(0);

    extern "system" fn restart(flow: u64) {
        CALLED_WITH.store(flow, SeqCst);
    }

    #[test]
    fn replaces_only_the_failure_menu() {
        const FLOW: u64 = 0x1234;
        let mut manager = [0u64; 0x20];
        manager[0x90 / 8] = FLOW;
        let mut game_data = [0u64; 0x40];
        game_data[0x170 / 8] = 2;
        let pointers = Box::leak(Box::new([manager.as_ptr() as u64, game_data.as_ptr() as u64]));
        let story = Story {
            restart: restart as *const () as u64,
            manager: &raw const pointers[0] as u64,
        };
        prepare(story, &raw const pointers[1] as u64);
        let wanted = |number, first, row| check_command(number, &|| vec![first, Some(0), Some(0)], || row);
        assert!(wanted(225, Some(0), Some(5020)), "the results");
        assert!(wanted(221, Some(1), Some(5020)), "another command");
        assert!(wanted(225, Some(1), Some(FIRST_MISSION)), "the first mission");
        assert!(wanted(225, Some(1), None), "the mission is not known");
        assert!(!running());
        assert_eq!(CALLED_WITH.load(SeqCst), 0);

        assert!(!wanted(225, Some(1), Some(5020)));
        assert_eq!(CALLED_WITH.swap(0, SeqCst), FLOW);
        assert!(running() && hides_results());
        assert!(!wanted(225, Some(1), Some(5020)), "the menu stays away");
        assert_eq!(CALLED_WITH.load(SeqCst), 0, "only once");

        assert!(retry(), "the count is the old one");
        assert_eq!(CALLED_WITH.swap(0, SeqCst), FLOW);
        assert!(!retry(), "only once");
        assert!(!hides_results(), "they may be what was missing");
        assert!(running());
        assert_eq!(update(9001, 3), None);
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert_eq!(update(9001, 3), Some(2), "the count to put back");
        assert!(!running());
        assert!(!retry(), "nothing is due");
    }
}
