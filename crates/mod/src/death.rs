//! Ends a run: the story starts anew, as after an ending, and the count of playthroughs is put back.

use crate::game::PlayerData;
use crate::log;
use ac6rl_core::memory::Memory;
use ac6rl_core::reset::{Progress, Restart};
use ac6rl_core::start::{FIRST_MISSION, playthrough};
use ac6rl_game::game_thread;
use ac6rl_game::process::Process;
use ac6rl_game::story::Story;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

/// What it takes: the game's function, and the player's data.
static STORY: OnceLock<(Story, PlayerData)> = OnceLock::new();
static RUNNING: Mutex<Option<Restart>> = Mutex::new(None);

/// The command that shows the results of a mission, or with 1 as its first value the failure menu.
const RESULTS: i32 = 225;

fn current() -> MutexGuard<'static, Option<Restart>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn prepare(story: Story, player: PlayerData) {
    let _ = STORY.set((story, player));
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

/// The count of playthroughs.
fn count() -> Option<i32> {
    let (_, player) = STORY.get()?;
    playthrough(&Process, player.address()?)
}

/// Asks for a restart again on the game's thread, if one should have come by now and did not.
pub fn retry_soon() {
    game_thread::run(Box::new(|| _ = retry()));
}

/// Returns whether the game was asked again. Only on the game's thread.
fn retry() -> bool {
    let count = count();
    // The lock must not be held while the game's function runs.
    let due = current().as_mut().is_some_and(|r| r.retry(count, Instant::now()));
    if due {
        log!("DEATH: the story did not begin again when it should have, trying again with the results");
    }
    due && ask_game()
}

/// Starts the story anew, unless that is under way. Returns whether it is now. Only on the game's
/// thread.
pub fn begin(why: &str) -> bool {
    if running() {
        return true;
    }
    if STORY.get().is_none() {
        log!("ERROR: {why}, but the story stays, the function for that was not found");
        return false;
    }
    let Some(count) = count() else {
        log!("ERROR: {why}, but the story stays, the count of playthroughs cannot be read");
        return false;
    };
    log!("DEATH: {why} in playthrough {}, the story begins again", count + 1);
    *current() = Some(Restart::new(count, Instant::now()));
    ask_game()
}

fn ask_game() -> bool {
    // SAFETY: the callers vouch for the thread, and have read the count, which is that of a save.
    let begun = STORY.get().is_some_and(|(story, _)| unsafe { story.begin() });
    if !begun {
        log!("ERROR: the story stays, the game is not ready");
        *current() = None;
    }
    begun
}

pub fn running() -> bool {
    current().is_some()
}

/// Whether the results are to stay closed.
pub fn hides_results() -> bool {
    current().as_ref().is_some_and(Restart::hides_results)
}

/// Follows a restart. Returns the count to put back once the player has arrived in the garage.
pub fn update(row: i32, playthrough: i32) -> Option<i32> {
    let mut running = current();
    let restart = running.as_mut()?;
    match restart.update(row, playthrough, Instant::now()) {
        Progress::Waiting => None,
        Progress::Stuck => {
            log!("ERROR: the mission goes on");
            retry_soon();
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
        prepare(story, PlayerData(&raw const pointers[1] as u64));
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
