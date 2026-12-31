//! The event scripts ("EMEVD") that missions are made of.

use crate::memory::u32_at;

/// How these files start.
pub const SIGNATURE: &[u8] = b"EVD\0\x00\xFF\x01\xFF";
pub const HEADER_SIZE: usize = 0x90;

const MAX_SIZE: usize = 0x100_0000;
const MAX_EVENTS: u32 = 100_000;

/// Size in bytes of the script that starts with this header. `None` if it is not one.
pub fn size(header: &[u8]) -> Option<usize> {
    let header = header.get(..HEADER_SIZE).filter(|h| h.starts_with(SIGNATURE))?;
    let word = |at| u32_at(header, at);
    let plausible = word(0x8)? == 0xCD && (1..=MAX_EVENTS).contains(&word(0x10)?) && word(0x14)? == 0;
    let size = plausible.then_some(word(0xC)? as usize)?;
    (HEADER_SIZE..=MAX_SIZE).contains(&size).then_some(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_plausible_scripts() {
        let script = |size: u32, events: u32| {
            let mut h = SIGNATURE.to_vec();
            h.extend([0xCD, size, events, 0].iter().flat_map(|w: &u32| w.to_le_bytes()));
            h.resize(HEADER_SIZE, 0);
            h
        };
        assert_eq!(size(&script(0x4000, 12)), Some(0x4000));
        assert_eq!(size(&script(0x4000, 0)), None, "no events");
        assert_eq!(size(&script(0x20, 1)), None, "smaller than its header");
        assert_eq!(size(&script(u32::MAX, 1)), None, "too large");
        assert_eq!(size(&script(0x4000, 1)[..0x80]), None, "cut short");
        assert_eq!(size(&[0; HEADER_SIZE]), None);
    }
}
