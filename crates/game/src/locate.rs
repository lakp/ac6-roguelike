//! Finds the game's functions and global objects.

use crate::module::GameModule;
use crate::process::Process;
use ac6rl_core::memory::Memory;
use ac6rl_core::pattern::{Pattern, relative_target};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
enum Resolve {
    /// The match, moved by this many bytes.
    At(i64),
    /// The address in the relative operand at the first offset, of an instruction ending at the second.
    Relative(usize, usize),
}

struct Site {
    name: &'static str,
    pattern: &'static str,
    resolve: Resolve,
}

pub const ADD_ITEM: &str = "AddItem";
pub const ADD_TO_INVENTORY: &str = "AddToInventory";
pub const NEW_ENTRY: &str = "NewInventoryEntry";
pub const EVENT_FLAG_MAN: &str = "EventFlagMan";
pub const GAME_DATA_MAN: &str = "GameDataMan";

/// The first five patterns were published by the Archipelago mod and The Grand Archives' table.
const SITES: &[Site] = &[
    Site {
        name: EVENT_FLAG_MAN,
        pattern: "48 8B 35 ?? ?? ?? ?? 83 F8 FF 0F 44 C1",
        resolve: Resolve::Relative(3, 7),
    },
    Site {
        name: GAME_DATA_MAN,
        pattern: "?? 8B 05 ?? ?? ?? ?? ?? 85 C0 ?? ?? ?? 8B 40 ?? C3",
        resolve: Resolve::Relative(3, 7),
    },
    // Matches just before a call to AddItem: E8 at +16.
    Site {
        name: ADD_ITEM,
        pattern: "?? 89 ?? ?? 8B ?? ?? 89 ?? ?? 8B D7 ?? 8D ?? ?? E8",
        resolve: Resolve::Relative(17, 21),
    },
    Site {
        name: "RemoveItem",
        pattern: "?? 83 EC ?? 8B F2 ?? 8B E9 ?? 85 C0 74",
        resolve: Resolve::At(-8),
    },
    Site {
        name: "AddCOAM",
        pattern: "?? 8B ?? ?? ?? 8D 0C 10 ?? 89 4C ?? 10",
        resolve: Resolve::At(0),
    },
    Site {
        name: ADD_TO_INVENTORY,
        pattern: "40 55 56 57 41 54 41 55 41 56 41 57 48 8D 6C 24 F9 48 81 EC ?? ?? ?? ?? 48 C7 45 C7 FE FF FF FF \
                  48 89 9C 24 ?? ?? ?? ?? 45 8B F1 45 8B F8 4C 8B EA 48 8B F1 83 CF FF 89 7D 4F 45 33 E4 \
                  44 89 65 53 44 89 A1 ?? ?? 00 00 0F B6 02 83 F8 07",
        resolve: Resolve::At(0),
    },
    Site {
        name: NEW_ENTRY,
        pattern: "48 8B C4 41 54 41 56 41 57 48 83 EC 50 48 C7 40 B8 FE FF FF FF 48 89 58 08 48 89 68 10 \
                  48 89 70 18 48 89 78 20 45 8B E1 45 8B F8 4C 8B F2 48 8B E9 80 BC 24 98 00 00 00 00 75 ?? \
                  80 B9 ?? ?? 00 00 00",
        resolve: Resolve::At(0),
    },
];

#[derive(Clone, Debug, Default)]
pub struct Found {
    pub matches: usize,
    /// Distinct resolved addresses, in the order their matches appear.
    pub targets: Vec<u64>,
}

impl Found {
    /// The target, if the pattern leaves no doubt about it.
    pub fn unique(&self) -> Option<u64> {
        match self.targets[..] {
            [one] => Some(one),
            _ => None,
        }
    }
}

/// Searches the game's code for every known site.
pub fn scan(module: &GameModule) -> BTreeMap<&'static str, Found> {
    let mut found: BTreeMap<_, _> = SITES.iter().map(|s| (s.name, Found::default())).collect();
    for range in &module.code {
        let code = read_code(range.start, (range.end - range.start) as usize);
        for site in SITES {
            let Some(pattern) = Pattern::parse(site.pattern) else {
                continue;
            };
            let entry = found.entry(site.name).or_default();
            for at in pattern.find_all(&code) {
                entry.matches += 1;
                let offset = match site.resolve {
                    Resolve::At(delta) => Some(at as i64 + delta),
                    Resolve::Relative(operand, end) => relative_target(&code, at + operand, at + end),
                };
                let target = offset.and_then(|o| range.start.checked_add_signed(o));
                if let Some(t) = target.filter(|t| module.contains(*t) && !entry.targets.contains(t)) {
                    entry.targets.push(t);
                }
            }
        }
    }
    found
}

/// Copies a code section, leaving unreadable pages as zeroes.
fn read_code(start: u64, len: usize) -> Vec<u8> {
    const CHUNK: usize = 0x10_0000;
    const PAGE: usize = 0x1000;
    let mut code = vec![0; len];
    for (i, chunk) in code.chunks_mut(CHUNK).enumerate() {
        let at = start + (i * CHUNK) as u64;
        if !Process.read(at, chunk) {
            for (j, page) in chunk.chunks_mut(PAGE).enumerate() {
                Process.read(at + (j * PAGE) as u64, page);
            }
        }
    }
    code
}

/// Names of the game's singletons and the addresses of the pointers to them.
/// Incomplete until the game has set up its reflection data.
pub fn singletons() -> BTreeMap<String, u64> {
    from_singleton::map()
        .iter()
        .map(|(name, ptr)| (name.clone(), ptr.as_ptr() as u64))
        .collect()
}
