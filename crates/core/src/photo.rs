//! Opens photo mode where the pause menu would have opened.
//!
//! The game's object for photo mode has a flag that asks for it. The game looks at it once per frame, clears
//! it, and opens photo mode if it can be used at that moment.

use crate::pattern::Pattern;
use std::time::{Duration, Instant};

/// Where the game looks at the flag, unless photo mode is open already.
pub const START: &str = "80 7B ?? 00 75 22 0F B6 93 ?? ?? 00 00 84 D2 74 17 48 8B CB E8 ?? ?? ?? ?? 84 C0 74 0B \
                         48 8B D7 48 8B CB E8 ?? ?? ?? ?? C6 83 ?? ?? 00 00 00";
pub const START_BYTES: usize = 47;

/// Where two bytes are in the object for photo mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flags {
    /// Not 0 while photo mode is open.
    pub open: u64,
    /// Not 0 if it is to open.
    pub wanted: u64,
}

impl Flags {
    /// Reads them from the code that matches `START`.
    pub fn read(code: &[u8]) -> Option<Self> {
        if Pattern::parse(START)?.find_all(code).first() != Some(&0) {
            return None;
        }
        let word = |at: usize| Some(u32::from_le_bytes(*code.get(at..)?.first_chunk()?));
        let (looked_at, cleared) = (word(9)?, word(42)?);
        (looked_at == cleared).then_some(Self {
            open: code[2].into(),
            wanted: looked_at.into(),
        })
    }
}

#[derive(Clone, Copy, Debug)]
enum State {
    /// Since when, if it was open before.
    Closed(Option<Instant>),
    Asked {
        since: Instant,
        last: Option<Instant>,
    },
    Open(Instant),
}

/// What to do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Set the flag, then go on.
    Ask,
    /// Nothing for now.
    Wait,
    /// It has opened, this long after the button was pressed. Go on until it closes.
    Opened(Duration),
    /// It has closed, after this time. That was all.
    Closed(Duration),
    /// The game does not open it now. That was all.
    Refused,
}

/// Follows photo mode from the press of the button until it closes.
#[derive(Clone, Copy, Debug)]
pub struct PhotoMode(State);

impl PhotoMode {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Self(State::Closed(None))
    }

    /// The pause button was pressed. Returns whether photo mode is to open, and `update` is to be called from now on.
    pub fn press(&mut self, now: Instant) -> bool {
        /// The press that closes photo mode can reach the pause menu too, and must not open it again.
        const REST: Duration = Duration::from_millis(400);
        match self.0 {
            State::Closed(since) if since.is_none_or(|s| now.duration_since(s) >= REST) => {
                self.0 = State::Asked { since: now, last: None };
                true
            }
            _ => false,
        }
    }

    /// `open` tells whether photo mode is open now.
    pub fn update(&mut self, open: bool, now: Instant) -> Step {
        /// The window that was refused may be in the way for a moment.
        const PATIENCE: Duration = Duration::from_millis(600);
        /// Enough for the game to open it, so that it does not do so twice.
        const INTERVAL: Duration = Duration::from_millis(150);
        match self.0 {
            State::Asked { since, .. } if open => {
                self.0 = State::Open(now);
                Step::Opened(now.duration_since(since))
            }
            State::Asked { since, .. } if now.duration_since(since) >= PATIENCE => {
                self.0 = State::Closed(None);
                Step::Refused
            }
            State::Asked { last: Some(last), .. } if now.duration_since(last) < INTERVAL => Step::Wait,
            State::Asked { since, .. } => {
                self.0 = State::Asked { since, last: Some(now) };
                Step::Ask
            }
            State::Open(since) if !open => {
                self.0 = State::Closed(Some(now));
                Step::Closed(now.duration_since(since))
            }
            State::Open(_) | State::Closed(_) => Step::Wait,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From 1.09.1.
    const CODE: [u8; START_BYTES] = [
        0x80, 0x7B, 0x10, 0x00, 0x75, 0x22, 0x0F, 0xB6, 0x93, 0x18, 0x04, 0x00, 0x00, 0x84, 0xD2, 0x74, 0x17, 0x48,
        0x8B, 0xCB, 0xE8, 0x2F, 0x0A, 0x00, 0x00, 0x84, 0xC0, 0x74, 0x0B, 0x48, 0x8B, 0xD7, 0x48, 0x8B, 0xCB, 0xE8,
        0x00, 0xFA, 0xFF, 0xFF, 0xC6, 0x83, 0x18, 0x04, 0x00, 0x00, 0x00,
    ];

    #[test]
    fn finds_the_flags() {
        let flags = Flags {
            open: 0x10,
            wanted: 0x418,
        };
        assert_eq!(Flags::read(&CODE), Some(flags));
        let mut other = CODE;
        other[42] = 0x19;
        assert_eq!(Flags::read(&other), None, "it clears another one");
        assert_eq!(Flags::read(&CODE[..40]), None);
    }

    #[test]
    fn opens_once_per_press() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let ms = Duration::from_millis;
        let mut photo = PhotoMode::new();
        assert!(photo.press(at(0)));
        assert_eq!(photo.update(false, at(0)), Step::Ask);
        assert_eq!(photo.update(false, at(16)), Step::Wait);
        assert!(!photo.press(at(20)), "it is under way");
        assert_eq!(photo.update(false, at(150)), Step::Ask);
        assert_eq!(photo.update(true, at(166)), Step::Opened(ms(166)));
        assert_eq!(photo.update(true, at(5000)), Step::Wait);
        assert!(!photo.press(at(5000)));
        assert_eq!(photo.update(false, at(5166)), Step::Closed(ms(5000)));
        assert!(!photo.press(at(5180)), "the same press closed it");
        assert!(photo.press(at(5600)));
    }

    #[test]
    fn gives_up_if_the_game_does_not_open_it() {
        let start = Instant::now();
        let mut photo = PhotoMode::new();
        assert!(photo.press(start));
        assert_eq!(photo.update(false, start), Step::Ask);
        let late = start + Duration::from_secs(1);
        assert_eq!(photo.update(false, late), Step::Refused);
        assert!(photo.press(late), "the next press tries again");
    }
}
