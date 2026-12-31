//! The game's event scripts ("EMEVD" files), which decide how missions run and end.

use crate::memory::u32_at;

/// Start of every script: signature, then little-endian, 64-bit, and two format switches.
pub const SIGNATURE: [u8; 8] = *b"EVD\0\x00\xFF\x01\xFF";
pub const HEADER_SIZE: usize = 0x90;

const VERSION: u32 = 0xCD;
const MAX_SIZE: usize = 0x100_0000;
const MAX_EVENTS: u32 = 100_000;

/// Size in bytes of the script that starts with this header. `None` if it is not one.
pub fn size(header: &[u8]) -> Option<usize> {
    let plausible = header.get(..HEADER_SIZE)?.starts_with(&SIGNATURE)
        && u32_at(header, 0x8)? == VERSION
        && (1..=MAX_EVENTS).contains(&u32_at(header, 0x10)?)
        && u32_at(header, 0x14)? == 0;
    let size = u32_at(header, 0xC)? as usize;
    (plausible && (HEADER_SIZE..=MAX_SIZE).contains(&size)).then_some(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(size: u32, events: u32) -> Vec<u8> {
        let mut h = SIGNATURE.to_vec();
        for word in [VERSION, size, events, 0] {
            h.extend(word.to_le_bytes());
        }
        h.resize(HEADER_SIZE, 0);
        h
    }

    #[test]
    fn accepts_only_plausible_headers() {
        assert_eq!(size(&header(0x4000, 12)), Some(0x4000));
        assert_eq!(size(&header(0x4000, 0)), None, "no events");
        assert_eq!(size(&header(0x20, 1)), None, "smaller than its header");
        assert_eq!(size(&header(u32::MAX, 1)), None, "too large");
        assert_eq!(size(&header(0x4000, 1)[..0x80]), None, "cut short");
        assert_eq!(size(&[0; HEADER_SIZE]), None);
    }
}
