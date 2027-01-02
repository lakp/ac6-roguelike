//! The full wipe: resets what outlasts a new start of the story. That is chests, arena, Loghunt and OS Tuning.

use crate::game::{self, EventFlags, Game, PlayerData};
use crate::log;
use crate::rewards::ledger;
use ac6rl_core::tuning::Tuning;
use ac6rl_core::watch::ranges;
use ac6rl_core::wipe::{chests, progress};
use ac6rl_game::game_thread;
use ac6rl_game::process::Process;
use ac6rl_game::records::Records;

/// Everything that a full wipe takes. There is none unless all of it was found, so that it never stops halfway.
pub struct Wipe {
    flags: EventFlags,
    /// Address of `GameDataMan`.
    game_data: u64,
    /// The flags of the chests with parts.
    chests: Vec<u32>,
    records: Records,
}

impl Wipe {
    /// Changes nothing yet.
    pub fn prepare(game: &Game, records: Records) -> Result<Self, &'static str> {
        if !game_thread::is_available() {
            return Err("the game's thread cannot be used");
        }
        let chests = game::tables().and_then(|t| chests(&Process, &t));
        Self::new(game.event_flags(), game.player_data(), chests, records)
    }

    fn new(
        flags: Option<EventFlags>,
        player: Option<PlayerData>,
        chests: Option<Vec<u32>>,
        records: Records,
    ) -> Result<Self, &'static str> {
        let flags = flags.filter(|f| f.read().is_some());
        let game_data = player
            .and_then(PlayerData::address)
            .filter(|g| Tuning::read(&Process, *g).is_some());
        Ok(Self {
            flags: flags.ok_or("the flags cannot be read")?,
            game_data: game_data.ok_or("the player's OS Tuning was not found")?,
            chests: chests.ok_or("the table of chests was not found")?,
            records,
        })
    }

    /// Resets what the story's new start has left. Only when the player has just arrived in the garage with their save.
    /// The garage's state machine has not begun yet then.
    pub fn apply(self) {
        turn_off(self.flags, "chests with parts", &self.chests);
        turn_off(self.flags, "arena, Loghunt and endings", &progress());
        // The windows of the loading screen are open by now.
        game_thread::run(Box::new(move || {
            // SAFETY: this is the game's thread, and the save is loaded.
            for line in unsafe { self.records.clear(self.game_data) } {
                log!("WIPE: {line}");
            }
        }));
        ledger().wiped();
    }
}

/// Turns off those of these flags that are on. `what` is for the log.
fn turn_off(event_flags: EventFlags, what: &str, flags: &[u32]) {
    let on = || {
        let state = event_flags.read()?;
        Some(flags.iter().copied().filter(|f| state.is_set(*f)).collect::<Vec<_>>())
    };
    let Some(before) = on() else {
        log!("ERROR: the flags of {what} cannot be read, they stay");
        return;
    };
    for flag in &before {
        event_flags.set(*flag, false);
    }
    log!(
        "WIPE: {what}: {} of {} flags were on: {}",
        before.len(),
        flags.len(),
        ranges(&before)
    );
    match on() {
        Some(left) if left.is_empty() => {}
        left => log!(
            "ERROR: flags of {what} are still on: {}",
            ranges(&left.unwrap_or_default())
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ac6rl_core::flags::fake;

    #[test]
    fn turns_off_only_these_flags() {
        let mut memory = [0u8; 0x200];
        let address = memory.as_mut_ptr() as u64;
        let manager = fake::manager(address, &[4470, 4471, 4472, 4473]);
        memory[..manager.len()].copy_from_slice(&manager);
        std::hint::black_box(&mut memory);
        let flags = EventFlags(std::hint::black_box(&address) as *const u64 as u64);

        // If anything is missing, there is no wipe at all.
        let records = Records::default();
        let tuning = [0u64; 11];
        let mut player = [0u64; 0x1370 / 8];
        player[0x1368 / 8] = std::hint::black_box(&tuning).as_ptr() as u64;
        let game_data = [0, std::hint::black_box(&player).as_ptr() as u64];
        let game_data = std::hint::black_box(&game_data).as_ptr() as u64;
        let data = PlayerData(std::hint::black_box(&game_data) as *const u64 as u64);
        let wipe = |flags, player, chests| Wipe::new(flags, player, chests, records).is_ok();
        assert!(wipe(Some(flags), Some(data), Some(vec![4470])));
        assert!(!wipe(None, Some(data), Some(vec![4470])));
        assert!(
            !wipe(Some(EventFlags(0x10)), Some(data), Some(vec![4470])),
            "flags that cannot be read"
        );
        assert!(!wipe(Some(flags), None, Some(vec![4470])));
        assert!(
            !wipe(Some(flags), Some(PlayerData(0x10)), Some(vec![4470])),
            "no OS Tuning"
        );
        assert!(!wipe(Some(flags), Some(data), None));

        turn_off(flags, "a test", &[4000, 4470, 4472, 9000]);
        let left = flags.read().unwrap();
        assert_eq!(left.set_flags(), [4471, 4473]);
        turn_off(EventFlags(0x10), "nothing", &[4471]);
    }
}
