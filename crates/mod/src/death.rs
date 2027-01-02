//! Ends a run: the story starts anew, as after an ending, and the count of playthroughs is put back.

use crate::game::PlayerData;
use crate::log;
use ac6rl_core::mission::FIRST_MISSION;
use ac6rl_core::reset::{Progress, Restart};
use ac6rl_core::sync::lock;
use ac6rl_game::game_thread;
use ac6rl_game::story::Story;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// The command that shows the results of a mission, or with 1 as its first value the failure menu.
const RESULTS: i32 = 225;

/// The hooks that notice deaths share it with the rules.
#[derive(Debug, Default)]
pub struct Deaths {
    /// What it takes: the game's function, and the player's data. The function is found through the hook for commands,
    /// which needs this already.
    story: OnceLock<(Story, PlayerData)>,
    restart: Mutex<Option<Restart>>,
}

impl Deaths {
    pub fn prepare(&self, story: Story, player: PlayerData) {
        let _ = self.story.set((story, player));
    }

    /// Ends the run if this command of a mission's state machine would open the failure menu. Returns
    /// whether the game is to run the command. `row` tells the current mission's row in `MissionParam`.
    /// Only on the game's thread.
    pub fn check_command(
        &self,
        number: i32,
        values: &dyn Fn() -> Vec<Option<i32>>,
        row: impl FnOnce() -> Option<i32>,
    ) -> bool {
        if number != RESULTS || values().first() != Some(&Some(1)) {
            return true;
        }
        match row() {
            // The story would go on after it.
            Some(FIRST_MISSION) => {
                log!("DEATH: the first mission was lost, it can be tried again");
                true
            }
            Some(row) => !self.begin(&format!("mission {row} was lost")),
            None => {
                log!("ERROR: a mission was lost, but the story stays, its row is not known");
                true
            }
        }
    }

    /// The count of playthroughs.
    fn count(&self) -> Option<i32> {
        self.story.get()?.1.playthrough()
    }

    /// Asks for a restart again on the game's thread, if one should have come by now and did not.
    pub fn retry_soon(self: &Arc<Self>) {
        let deaths = Arc::clone(self);
        game_thread::run(Box::new(move || _ = deaths.retry()));
    }

    /// Returns whether the game was asked again. Only on the game's thread.
    fn retry(&self) -> bool {
        let count = self.count();
        // The lock must not be held while the game's function runs.
        let due = lock(&self.restart)
            .as_mut()
            .is_some_and(|r| r.retry(count, Instant::now()));
        if due {
            log!("DEATH: the story did not begin again when it should have, trying again with the results");
        }
        due && self.ask_game()
    }

    /// Starts the story anew, unless that is under way. Returns whether it is now. Only on the game's
    /// thread.
    pub fn begin(&self, why: &str) -> bool {
        if self.running() {
            return true;
        }
        if self.story.get().is_none() {
            log!("ERROR: {why}, but the story stays, the function for that was not found");
            return false;
        }
        let Some(count) = self.count() else {
            log!("ERROR: {why}, but the story stays, the count of playthroughs cannot be read");
            return false;
        };
        log!("DEATH: {why} in playthrough {}, the story begins again", count + 1);
        *lock(&self.restart) = Some(Restart::new(count, Instant::now()));
        self.ask_game()
    }

    fn ask_game(&self) -> bool {
        // SAFETY: the callers vouch for the thread, and have read the count, which is that of a save.
        let begun = self.story.get().is_some_and(|(story, _)| unsafe { story.begin() });
        if !begun {
            log!("ERROR: the story stays, the game is not ready");
            *lock(&self.restart) = None;
        }
        begun
    }

    pub fn running(&self) -> bool {
        lock(&self.restart).is_some()
    }

    /// Whether the results are to stay closed.
    pub fn hides_results(&self) -> bool {
        lock(&self.restart).as_ref().is_some_and(Restart::hides_results)
    }

    /// Follows a restart. Returns the count to put back once the player has arrived in the garage.
    pub fn update(self: &Arc<Self>, row: i32, playthrough: i32) -> Option<i32> {
        let mut running = lock(&self.restart);
        let restart = running.as_mut()?;
        match restart.update(row, playthrough, Instant::now()) {
            Progress::Waiting => None,
            Progress::Stuck => {
                log!("ERROR: the mission goes on");
                self.retry_soon();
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::PLAYTHROUGH;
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
        game_data[PLAYTHROUGH as usize / 8] = 2;
        let pointers = Box::leak(Box::new([manager.as_ptr() as u64, game_data.as_ptr() as u64]));
        let story = Story {
            restart: restart as *const () as u64,
            manager: &raw const pointers[0] as u64,
        };
        let deaths = Arc::new(Deaths::default());
        deaths.prepare(story, PlayerData(&raw const pointers[1] as u64));
        let wanted = |number, first, row| deaths.check_command(number, &|| vec![first, Some(0), Some(0)], || row);
        assert!(wanted(225, Some(0), Some(5020)), "the results");
        assert!(wanted(221, Some(1), Some(5020)), "another command");
        assert!(wanted(225, Some(1), Some(FIRST_MISSION)), "the first mission");
        assert!(wanted(225, Some(1), None), "the mission is not known");
        assert!(!deaths.running());
        assert_eq!(CALLED_WITH.load(SeqCst), 0);

        assert!(!wanted(225, Some(1), Some(5020)));
        assert_eq!(CALLED_WITH.swap(0, SeqCst), FLOW);
        assert!(deaths.running() && deaths.hides_results());
        assert!(!wanted(225, Some(1), Some(5020)), "the menu stays away");
        assert_eq!(CALLED_WITH.load(SeqCst), 0, "only once");

        assert!(deaths.retry(), "the count is the old one");
        assert_eq!(CALLED_WITH.swap(0, SeqCst), FLOW);
        assert!(!deaths.retry(), "only once");
        assert!(!deaths.hides_results(), "they may be what was missing");
        assert!(deaths.running());
        assert_eq!(deaths.update(9001, 3), None);
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert_eq!(deaths.update(9001, 3), Some(2), "the count to put back");
        assert!(!deaths.running());
        assert!(!deaths.retry(), "nothing is due");
    }
}
