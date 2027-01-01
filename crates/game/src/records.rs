//! Clears what a save holds of the arena, the Loghunt and OS Tuning, with the game's own functions.
//!
//! For a new game, one function of the game clears everything a save holds, one object after another. That
//! would be too much here, so only the functions for the arena and the Loghunt are read from its code. It has none for
//! OS Tuning alone. The game lowers a level by writing it, and so does this.

use crate::extent::bounds;
use crate::module::GameModule;
use crate::process::Process;
use ac6rl_core::memory::Memory;
use ac6rl_core::pattern::{Pattern, relative_target};
use ac6rl_core::tuning::Tuning;

/// Where `GameDataMan` has the pointers to the objects.
const OBJECTS: [(&str, u8); 2] = [("arena record", 0x58), ("Loghunt", 0x68)];
/// In `GameDataMan`: the pointer to `PlayerGameData`. In that: the number of OST chips.
const PLAYER: u64 = 0x8;
const CHIPS: u64 = 0x138;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Records {
    /// One function for each of the objects.
    clear: [u64; OBJECTS.len()],
}

impl Records {
    /// `clear_all` is the function that clears everything.
    pub fn find(module: &GameModule, clear_all: u64) -> Result<Self, String> {
        let range = bounds(module, clear_all).filter(|b| b.start == clear_all);
        let range = range.ok_or("the function that clears a save is not known")?;
        let code = Process.bytes(range.start, (range.end - range.start) as usize);
        let found = Self::read(&code.ok_or("its code cannot be read")?, clear_all)?;
        match found.clear.iter().all(|f| module.is_code(*f)) {
            true => Ok(found),
            false => Err("its code leads nowhere".into()),
        }
    }

    fn read(code: &[u8], start: u64) -> Result<Self, String> {
        let mut clear = [0; OBJECTS.len()];
        for ((name, offset), clear) in OBJECTS.iter().zip(&mut clear) {
            // mov rcx, [rax + offset]; test rcx, rcx; je; call
            let pattern = Pattern::parse(&format!("48 8B 48 {offset:02X} 48 85 C9 74 ?? E8 ?? ?? ?? ??"));
            let places = pattern.ok_or("bad pattern")?.find_all(code);
            let [at] = places[..] else {
                return Err(format!("{} places in its code clear the {name}", places.len()));
            };
            let target = relative_target(code, at + 10, at + 14).and_then(|o| start.checked_add_signed(o));
            *clear = target.ok_or("its code cannot be followed")?;
        }
        Ok(Self { clear })
    }

    pub fn functions(&self) -> [u64; OBJECTS.len()] {
        self.clear
    }

    /// Clears the two and OS Tuning, and takes all OST chips. Returns what they held before and after, for the log.
    ///
    /// # Safety
    /// Only on the game's thread, while a save is loaded, and with what `find` returned. `game_data` must be the
    /// address of `GameDataMan`.
    pub unsafe fn clear(&self, game_data: u64) -> Vec<String> {
        let mut done = Vec::new();
        for ((name, offset), function) in OBJECTS.iter().zip(self.clear) {
            let Some(object) = Process.ptr(game_data + u64::from(*offset)) else {
                done.push(format!("ERROR: the {name} stays, it is not there"));
                continue;
            };
            let before = numbers(object);
            // SAFETY: the caller vouches for the function, which the game calls in the same way.
            unsafe { std::mem::transmute::<*const (), unsafe extern "system" fn(u64)>(function as _)(object) };
            done.push(format!("{name}: {before} -> {}", numbers(object)));
        }
        done.push(reset_tuning(game_data));
        let chips = Process.ptr(game_data + PLAYER).map(|p| p + CHIPS);
        let before = chips.and_then(|at| Process.i32(at));
        // SAFETY: the number of chips of the save that is loaded.
        let written = chips
            .filter(|_| before.is_some())
            .is_some_and(|at| unsafe { Process.write(at, &0i32.to_le_bytes()) });
        done.push(match before.filter(|_| written) {
            Some(before) => format!("OST chips: {before} -> 0"),
            None => "ERROR: the OST chips stay, their number was not found".into(),
        });
        done
    }
}

/// Sets every level to 0. Returns what they were, for the log.
fn reset_tuning(game_data: u64) -> String {
    let Some(before) = Tuning::read(&Process, game_data) else {
        return "ERROR: OS Tuning stays, its levels were not found".into();
    };
    // SAFETY: a new game has these levels.
    unsafe { Process.write(before.address, &[0; Tuning::SIZE]) };
    match Tuning::read(&Process, game_data) {
        Some(after) if after.levels.iter().all(|l| *l == 0) => format!("OS Tuning: {:?} -> 0", before.levels),
        _ => "ERROR: OS Tuning is still there".into(),
    }
}

/// The sizes of an object's two lists, and the two numbers that the Loghunt has after them: points and rank.
fn numbers(object: u64) -> String {
    let numbers = [0x10, 0x28, 0x2C].map(|at| Process.i32(object + at));
    let numbers = numbers.map(|n| n.map_or("?".into(), |n| n.to_string()));
    format!("[{}]", numbers.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 0x1000;

    /// Code that clears the objects at these offsets, with a function 0x100 further on for each.
    fn code(offsets: &[u8]) -> Vec<u8> {
        let one = |(i, offset): (usize, &u8)| {
            let mut code = vec![0x48, 0x8B, 0x48, *offset, 0x48, 0x85, 0xC9, 0x74, 0x0C, 0xE8];
            code.extend((0x100 * (i as i32 + 1)).to_le_bytes());
            code
        };
        offsets.iter().enumerate().flat_map(one).collect()
    }

    #[test]
    fn reads_the_functions_from_the_code() {
        let found = Records::read(&code(&[0x50, 0x58, 0x60, 0x68, 0x70]), START).unwrap();
        // Each is counted from the end of its call, and a piece of code has 14 bytes.
        let at = |i: u64| START + 14 * i + 0x100 * i;
        assert_eq!(found.functions(), [at(2), at(4)]);
        assert!(Records::read(&code(&[0x58, 0x70]), START).is_err());
        assert!(Records::read(&code(&[0x58, 0x68, 0x68]), START).is_err());
    }

    #[test]
    fn clears_only_these_objects() {
        unsafe extern "system" fn clear(object: u64) {
            // SAFETY: one of the objects below.
            unsafe { (object as *mut i32).add(4).write_volatile(0) };
        }
        let mut objects = [[7i32; 0x60]; 4];
        let [arena, other, loghunt, plates] = objects.each_mut().map(|o| o.as_mut_ptr() as u64);
        // The levels, whether all are at their highest, and something else.
        let mut tuning = [5i32; 22];
        let mut player = [7u64; 0x1370 / 8];
        player[0x1368 / 8] = tuning.as_mut_ptr() as u64;
        let mut game_data = [0u64; 0x10];
        for (offset, object) in [
            (0x8, player.as_mut_ptr() as u64),
            (0x58, arena),
            (0x60, other),
            (0x68, loghunt),
            (0x70, plates),
        ] {
            game_data[offset / 8] = object;
        }
        let records = Records {
            clear: [clear as *const () as u64; 2],
        };
        // SAFETY: the function and the objects are those above.
        let done = unsafe { records.clear(std::hint::black_box(&game_data).as_ptr() as u64) };
        assert_eq!(done[1], "Loghunt: [7, 7, 7] -> [0, 7, 7]");
        assert_eq!(done[3], "OST chips: 7 -> 0");
        assert_eq!(done[2], format!("OS Tuning: {:?} -> 0", [5; 20]));
        let objects = std::hint::black_box(&objects);
        assert_eq!(
            objects.map(|o| o[4]),
            [0, 7, 0, 7],
            "the online arena's name plates stay"
        );
        let tuning = std::hint::black_box(&tuning);
        assert_eq!((&tuning[..20], tuning[20] & 0xFF, tuning[21]), (&[0; 20][..], 0, 5));
        let player = std::hint::black_box(&player);
        assert_eq!(player.iter().filter(|n| **n != 7).count(), 2, "only the chips");
        assert_eq!(player[0x138 / 8], 0);
    }
}
