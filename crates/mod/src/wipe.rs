//! The full wipe: resets what outlasts a new start of the story. That is chests, arena, Loghunt and OS Tuning.

use crate::game::{EventFlags, Game, PlayerData};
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
        let chests = game.tables().and_then(|t| chests(&Process, &t));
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

    #[test]
    fn turns_off_only_these_flags() {
        // Flags 4000 to 4999, in one block: the manager, the head of its tree, and the tree's only node.
        let mut block = [0u8; 128];
        block[470 / 8] = 0b0000_0011; // 4470 and 4471
        block[472 / 8] = 0b1100_0000; // 4472 and 4473
        let (mut manager, mut head, mut node) = ([0u64; 8], [0u64; 8], [0u64; 8]);
        head[1] = node.as_ptr() as u64;
        head[3] = 1 << 8;
        node[0] = head.as_ptr() as u64;
        node[2] = head.as_ptr() as u64;
        node[4] = 4;
        node[5] = 3;
        node[6] = block.as_ptr() as u64;
        manager[3] = 1000 << 32;
        manager[4] = 125;
        manager[7] = head.as_ptr() as u64;
        // Any address will do, as no flag is in a block of this kind.
        manager[5] = head.as_ptr() as u64;
        let manager = std::hint::black_box(&mut manager).as_ptr() as u64;
        let flags = EventFlags(std::hint::black_box(&manager) as *const u64 as u64);
        std::hint::black_box((&mut block, &mut head, &mut node));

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
        assert_eq!(std::hint::black_box(&block)[58..60], [0b0000_0001, 0b0100_0000]);
    }
}
