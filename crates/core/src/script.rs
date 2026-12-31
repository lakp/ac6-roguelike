//! The files that decide how missions run and end: event scripts ("EMEVD"), and the state
//! machines ("ESD") that start the events and wait for them to end.

use crate::memory::{u32_at, u64_at};
use std::collections::BTreeSet;

/// How each kind of file starts. The version of the state machines is not known, so both of the
/// variants in the series are listed.
pub const SIGNATURES: [&[u8]; 3] = [b"EVD\0\x00\xFF\x01\xFF", b"fsSL", b"fSSL"];
pub const HEADER_SIZE: usize = 0x90;

const MAX_SIZE: usize = 0x100_0000;
const MAX_EVENTS: u32 = 100_000;
/// A state machine's size field does not count what comes before its data.
const MACHINE_DATA: usize = 0x6C;

/// Size in bytes of the file that starts with this header. `None` if it is not one.
pub fn size(header: &[u8]) -> Option<usize> {
    let header = header.get(..HEADER_SIZE)?;
    let word = |at| u32_at(header, at);
    let size = if header.starts_with(SIGNATURES[0]) {
        let plausible = word(0x8)? == 0xCD && (1..=MAX_EVENTS).contains(&word(0x10)?) && word(0x14)? == 0;
        plausible.then_some(word(0xC)? as usize)?
    } else if SIGNATURES[1..].iter().any(|s| header.starts_with(s)) {
        let plausible = word(0x4)? <= 0xFF && word(0x8)? <= 0xFF && word(0x8)? == word(0xC)?;
        plausible.then_some((word(0x14)? as usize).checked_add(MACHINE_DATA)?)?
    } else {
        return None;
    };
    (HEADER_SIZE..=MAX_SIZE).contains(&size).then_some(size)
}

const EVENT_SIZE: usize = 0x30;
pub const INSTRUCTION_SIZE: usize = 0x20;
const PARAMETER_SIZE: usize = 0x20;

#[derive(Clone, Copy, Debug)]
struct Instruction<'a> {
    offset: usize,
    kind: (u32, u32),
    args: &'a [u8],
    /// Some of the arguments are filled in from the event's parameters.
    parametrised: bool,
}

/// Every event with its instructions. `None` if anything points outside the file.
fn events(script: &[u8]) -> Option<Vec<(u32, Vec<Instruction<'_>>)>> {
    let word = |at| usize::try_from(u64_at(script, at)?).ok();
    let (count, table) = (word(0x10)?, word(0x18)?);
    let (instructions, parameters, arguments) = (word(0x28)?, word(0x58)?, word(0x78)?);
    if count > MAX_EVENTS as usize {
        return None;
    }
    let mut out = Vec::new();
    for e in 0..count {
        let event = table.checked_add(e * EVENT_SIZE)?;
        let field = |i: usize| word(event.checked_add(8 * i)?);
        let id = u32::try_from(field(0)?).ok()?;
        let mut parametrised = BTreeSet::new();
        let parameter_count = field(3)?;
        if parameter_count > 0 {
            let first = parameters.checked_add(field(4)?)?;
            for p in 0..parameter_count {
                parametrised.insert(word(first.checked_add(p.checked_mul(PARAMETER_SIZE)?)?)?);
            }
        }
        let first = instructions.checked_add(field(2)?)?;
        let mut list = Vec::new();
        for i in 0..field(1)? {
            let offset = first.checked_add(i.checked_mul(INSTRUCTION_SIZE)?)?;
            let bytes = script.get(offset..offset.checked_add(INSTRUCTION_SIZE)?)?;
            let len = usize::try_from(u64_at(bytes, 0x8)?).ok()?;
            let args = if len == 0 {
                &[][..]
            } else {
                let start = arguments.checked_add(u32_at(bytes, 0x10)? as usize)?;
                script.get(start..start.checked_add(len)?)?
            };
            list.push(Instruction {
                offset,
                kind: (u32_at(bytes, 0)?, u32_at(bytes, 4)?),
                args,
                parametrised: parametrised.contains(&i),
            });
        }
        out.push((id, list));
    }
    Some(out)
}

/// One instruction to replace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub event: u32,
    pub offset: usize,
    pub old: [u8; INSTRUCTION_SIZE],
    pub new: [u8; INSTRUCTION_SIZE],
}

const INITIALIZE_FOR_MACHINE: (u32, u32) = (2000, 7);
/// `Set SpEffect` on nobody, which the game's own scripts use to do nothing.
const DO_NOTHING: (u32, u32) = (2004, 8);

impl Instruction<'_> {
    /// Whether this holds up its event until something about the mission becomes true.
    fn waits(&self) -> bool {
        // The first argument is the condition group. Group 0 makes the event wait.
        if self.parametrised || self.args.first() != Some(&0) {
            return false;
        }
        match self.kind {
            // Another group; time; areas and distances; destroyed objects.
            (0, 0) | (1, 0 | 1) | (3, 2 | 3) | (5, 0) => true,
            // Whether a character has loaded, and whether the player can act.
            (4, 7 | 1005) => false,
            // Characters. Those about the player would report a death or an unrelated effect.
            (4, _) => !matches!(u32_at(self.args, 4), Some(10_000 | 20_000)),
            _ => false,
        }
    }

    fn restarts_event(&self) -> bool {
        const RESTART: u8 = 1;
        let ends = matches!(
            self.kind,
            (1000, 2 | 4 | 6 | 8 | 11) | (1003, 2 | 4 | 6 | 8 | 10 | 13 | 1003 | 1006 | 1010 | 1013) | (1004 | 1005, 2)
        );
        ends && self.args.first() == Some(&RESTART)
    }
}

/// Edits that make the picked events of a mission's script end without waiting for anything.
/// Empty if this is not a mission's script.
///
/// Leaves out events that restart themselves, which would then never pause.
pub fn without_waits(script: &[u8], pick: impl Fn(u32) -> bool) -> Vec<Edit> {
    let Some(events) = events(script) else {
        return Vec::new();
    };
    let all = || events.iter().flat_map(|e| &e.1);
    let bytes = |i: &Instruction| script[i.offset..].first_chunk::<INSTRUCTION_SIZE>().copied();
    let nothing = all()
        .find(|i| i.kind == DO_NOTHING && !i.parametrised && i.args.len() >= 8 && i.args.iter().all(|b| *b == 0))
        .and_then(bytes);
    let Some(new) = nothing.filter(|_| all().any(|i| i.kind == INITIALIZE_FOR_MACHINE)) else {
        return Vec::new();
    };
    events
        .iter()
        .filter(|(id, list)| *id != 0 && pick(*id) && !list.iter().any(Instruction::restarts_event))
        .flat_map(|(id, list)| list.iter().filter(|i| i.waits()).map(move |i| (*id, i)))
        .filter_map(|(event, i)| {
            Some(Edit {
                event,
                offset: i.offset,
                old: bytes(i)?,
                new,
            })
        })
        .collect()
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
        for signature in [1, 2] {
            assert_eq!(size(&header(signature, &[1, 3, 3, 0x54, 0x1000])), Some(0x106C));
            assert_eq!(size(&header(signature, &[1, 3, 2, 0x54, 0x1000])), None);
            assert_eq!(size(&header(signature, &[1, 3, 3, 0x54, u32::MAX])), None);
        }
    }

    type Event<'a> = (u32, &'a [((u32, u32), &'a [u32])]);
    type Listing<'a> = &'a [Event<'a>];

    /// Builds a script. `parametrised` marks the first instruction of that event.
    fn script(events: Listing, parametrised: Option<u32>) -> Vec<u8> {
        let instruction_count: usize = events.iter().map(|e| e.1.len()).sum();
        let table = HEADER_SIZE;
        let instructions = table + events.len() * EVENT_SIZE;
        let parameters = instructions + instruction_count * INSTRUCTION_SIZE;
        let arguments = parameters + PARAMETER_SIZE;
        let mut out = vec![0; arguments];
        out[..8].copy_from_slice(SIGNATURES[0]);
        let mut put = |at: usize, v: usize| out[at..at + 8].copy_from_slice(&(v as u64).to_le_bytes());
        for (at, v) in [
            (0x10, events.len()),
            (0x18, table),
            (0x28, instructions),
            (0x58, parameters),
            (0x78, arguments),
        ] {
            put(at, v);
        }
        let (mut next, mut data) = (0, Vec::new());
        for (e, (id, list)) in events.iter().enumerate() {
            let at = table + e * EVENT_SIZE;
            put(at, *id as usize);
            put(at + 8, list.len());
            put(at + 16, next * INSTRUCTION_SIZE);
            put(at + 24, usize::from(parametrised == Some(*id)));
            for ((bank, index), args) in *list {
                let at = instructions + next * INSTRUCTION_SIZE;
                put(at, *bank as usize | (*index as usize) << 32);
                put(at + 8, args.len() * 4);
                put(at + 16, data.len());
                data.extend(args.iter().flat_map(|w| w.to_le_bytes()));
                next += 1;
            }
        }
        out.extend(data);
        out
    }

    const BOSS_DEAD: ((u32, u32), &[u32]) = ((4, 2), &[0, 200, 0]);
    const NOTHING: ((u32, u32), &[u32]) = (DO_NOTHING, &[0, 0]);
    const START: Event = (0, &[(INITIALIZE_FOR_MACHINE, &[0, 10, 0])]);

    #[test]
    fn removes_only_waits_about_the_mission() {
        let other_group = ((4, 2), &[1u32, 200, 0][..]);
        let player_dead = ((4, 0), &[0u32, 10_000, 1][..]);
        let restart = ((1000, 4), &[1u32][..]);
        let s = script(
            &[
                START,
                (10, &[other_group, BOSS_DEAD, NOTHING]),
                (11, &[player_dead, NOTHING]),
                (12, &[BOSS_DEAD, restart]),
                (13, &[BOSS_DEAD, NOTHING]),
                (14, &[BOSS_DEAD, NOTHING]),
            ],
            Some(13),
        );
        let edits = without_waits(&s, |id| id != 14);
        assert_eq!(edits.iter().map(|e| e.event).collect::<Vec<_>>(), [10]);
        let mut edited = s.clone();
        edited[edits[0].offset..][..INSTRUCTION_SIZE].copy_from_slice(&edits[0].new);
        let after = events(&edited).unwrap();
        let kinds: Vec<_> = after[1].1.iter().map(|i| i.kind).collect();
        assert_eq!(kinds, [(4, 2), DO_NOTHING, DO_NOTHING]);
        assert_eq!(edits[0].old, s[edits[0].offset..][..INSTRUCTION_SIZE]);
    }

    #[test]
    fn ignores_other_and_damaged_scripts() {
        let s = script(&[(10, &[BOSS_DEAD, NOTHING])], None);
        assert!(
            without_waits(&s, |_| true).is_empty(),
            "not controlled by a state machine"
        );
        let mut s = script(&[START, (10, &[BOSS_DEAD, NOTHING])], None);
        assert_eq!(without_waits(&s, |_| true).len(), 1);
        s[HEADER_SIZE + EVENT_SIZE + 16] = 0xFF;
        s[HEADER_SIZE + EVENT_SIZE + 20] = 0xFF;
        assert!(without_waits(&s, |_| true).is_empty(), "damaged");
    }
}
