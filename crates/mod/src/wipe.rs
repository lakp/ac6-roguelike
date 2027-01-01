//! Resets what outlasts a new start of the story: chests, and the flags for arena and Loghunt progress.

use crate::debug::set_flag;
use crate::log;
use ac6rl_core::flags::Snapshot;
use ac6rl_core::watch::ranges;
use ac6rl_game::process::Process;

/// Turns off those of these flags that are on. `manager` is the address of `CSEventFlagMan`, and `what` is for the
/// log.
pub fn turn_off(manager: u64, what: &str, flags: &[u32]) {
    let on = || {
        let state = Snapshot::read(&Process, manager, u32::MAX)?;
        Some(flags.iter().copied().filter(|f| state.is_set(*f)).collect::<Vec<_>>())
    };
    let Some(before) = on() else {
        log!("ERROR: the flags of {what} cannot be read, they stay");
        return;
    };
    for flag in &before {
        set_flag(manager, *flag, false);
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
        let address = std::hint::black_box(&mut manager).as_ptr() as u64;
        std::hint::black_box((&mut block, &mut head, &mut node));

        turn_off(address, "a test", &[4000, 4470, 4472, 9000]);
        let left = Snapshot::read(&Process, address, u32::MAX).unwrap();
        assert_eq!(left.set_flags(), [4471, 4473]);
        turn_off(0x10, "nothing", &[4471]);
        assert_eq!(std::hint::black_box(&block)[58..60], [0b0000_0001, 0b0100_0000]);
    }
}
