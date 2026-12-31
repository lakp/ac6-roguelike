//! The files that decide how missions run and end: event scripts ("EMEVD"), and the state
//! machines ("ESD") that start the events and wait for them.

use crate::memory::u32_at;

/// The first eight bytes of each kind of file, in the variants this game uses.
pub const SIGNATURES: [[u8; 8]; 2] = [*b"EVD\0\x00\xFF\x01\xFF", *b"fsSL\x01\0\0\0"];
pub const HEADER_SIZE: usize = 0x90;

const MAX_SIZE: usize = 0x100_0000;
const MAX_EVENTS: u32 = 100_000;
/// A state machine's size field does not count what comes before its data.
const MACHINE_DATA: usize = 0x6C;

/// Size in bytes of the file that starts with this header. `None` if it is not one.
pub fn size(header: &[u8]) -> Option<usize> {
    let header = header.get(..HEADER_SIZE)?;
    let word = |at| u32_at(header, at);
    let size = if header.starts_with(&SIGNATURES[0]) {
        let plausible = word(0x8)? == 0xCD && (1..=MAX_EVENTS).contains(&word(0x10)?) && word(0x14)? == 0;
        plausible.then_some(word(0xC)? as usize)?
    } else if header.starts_with(&SIGNATURES[1]) {
        let plausible = (1..=3).contains(&word(0x8)?) && word(0x8)? == word(0xC)? && word(0x10)? == 0x54;
        plausible.then_some((word(0x14)? as usize).checked_add(MACHINE_DATA)?)?
    } else {
        return None;
    };
    (HEADER_SIZE..=MAX_SIZE).contains(&size).then_some(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(signature: usize, words: &[u32]) -> Vec<u8> {
        let mut h = SIGNATURES[signature].to_vec();
        h.extend(words.iter().flat_map(|w| w.to_le_bytes()));
        h.resize(HEADER_SIZE, 0);
        h
    }

    #[test]
    fn accepts_only_plausible_scripts() {
        let script = |size, events| header(0, &[0xCD, size, events, 0]);
        assert_eq!(size(&script(0x4000, 12)), Some(0x4000));
        assert_eq!(size(&script(0x4000, 0)), None, "no events");
        assert_eq!(size(&script(0x20, 1)), None, "smaller than its header");
        assert_eq!(size(&script(u32::MAX, 1)), None, "too large");
        assert_eq!(size(&script(0x4000, 1)[..0x80]), None, "cut short");
        assert_eq!(size(&[0; HEADER_SIZE]), None);
    }

    #[test]
    fn accepts_only_plausible_state_machines() {
        assert_eq!(size(&header(1, &[3, 3, 0x54, 0x1000])), Some(0x106C));
        assert_eq!(size(&header(1, &[3, 2, 0x54, 0x1000])), None);
        assert_eq!(size(&header(1, &[3, 3, 0x54, u32::MAX])), None);
    }
}
