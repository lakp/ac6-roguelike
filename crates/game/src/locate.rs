//! Finds the game's functions and global objects.

use crate::capture::bounds;
use crate::module::GameModule;
use ac6rl_core::pattern::{Pattern, relative_target};
use std::collections::{BTreeMap, BTreeSet};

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
pub const ANNOUNCE_ITEM: &str = "AddItemAnnounced";
pub const ADD_FROM_CHEST: &str = "AddFromChest";
/// Hands out what a chest holds.
pub const EMPTY_CHEST: &str = "EmptyChest";
/// Goes through the Loghunt rewards during the results, and gives those that are due.
pub const GIVE_LOGHUNT: &str = "GiveLoghuntRewards";
/// Tells whether a Loghunt reward is due.
pub const LOGHUNT_STATE: &str = "LoghuntRewardState";
/// Makes room in the list of Loghunt rewards.
pub const LOGHUNT_GROW: &str = "GrowLoghuntList";
/// Gives the player a part at a fixed point in the story.
pub const GIVE_FIXED: &str = "GiveFixedPart";
/// Makes the menu step that shows large popups for new parts.
pub const REWARD_POPUP: &str = "RewardPopup";
pub const CREATE_STEP: &str = "CreateMenuStep";
/// Runs a menu step that consists of an open window.
pub const RUN_WINDOW: &str = "RunWindow";
pub const SET_HEALTH: &str = "SetHealth";
pub const NEW_GAME: &str = "NewGame";
pub const RESET_PLAYER: &str = "ResetPlayer";
/// Puts a part in a slot of the AC, or nothing.
pub const EQUIP: &str = "EquipPart";
pub const REMOVE_ITEM: &str = "RemoveItem";
/// Finds a text by its group and number.
pub const LOOK_UP_TEXT: &str = "LookUpText";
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
        name: REMOVE_ITEM,
        pattern: "?? 83 EC ?? 8B F2 ?? 8B E9 ?? 85 C0 74",
        resolve: Resolve::At(-8),
    },
    Site {
        name: "AddCOAM",
        pattern: "?? 8B ?? ?? ?? 8D 0C 10 ?? 89 4C ?? 10",
        resolve: Resolve::At(0),
    },
    // The two callers that pass an add-item function on: the shop's, and the one for rewards.
    Site {
        name: ANNOUNCE_ITEM,
        pattern: "4C 8D 05 ?? ?? ?? ?? 8B D3 48 8D 4C 24 48 E8 ?? ?? ?? ?? 84 C0 74",
        resolve: Resolve::Relative(3, 7),
    },
    // Two calls in the function that empties a chest.
    Site {
        name: ADD_FROM_CHEST,
        pattern: "89 75 6F 8B D3 48 8D 4D 6F E8 ?? ?? ?? ?? 85 C0 74",
        resolve: Resolve::Relative(10, 14),
    },
    Site {
        name: EMPTY_CHEST,
        pattern: "4C 8B DC 55 41 57 49 8D 6B A1 48 81 EC C8 00 00 00 8B 02 4C 8B F9 85 C0 0F 84 ?? ?? ?? ?? \
                  49 89 5B 08",
        resolve: Resolve::At(0),
    },
    // A call in the results screen's function for Loghunt rewards.
    Site {
        name: GIVE_LOGHUNT,
        pattern: "48 8B 48 40 E8 ?? ?? ?? ?? 90 48 8D 54 24 30 48 8B 4B 08 E8 ?? ?? ?? ?? 4C 8D 44 24 30 48 8B 13 \
                  48 8B CF E8",
        resolve: Resolve::Relative(5, 9),
    },
    // Two calls in the function that goes through them.
    Site {
        name: LOGHUNT_STATE,
        pattern: "48 8D 55 50 49 8B CF E8 ?? ?? ?? ?? 83 F8 01 0F 85 ?? ?? ?? ?? 48 8D 45 50 48 89 45 58 \
                  8B 45 40 89 45 50 BA 01 00 00 00 48 8D 4D 50 E8",
        resolve: Resolve::Relative(8, 12),
    },
    Site {
        name: LOGHUNT_GROW,
        pattern: "8B 45 40 89 45 50 BA 01 00 00 00 48 8D 4D 50 E8 ?? ?? ?? ?? 84 C0 0F 84 ?? ?? ?? ?? \
                  49 8B 46 10 48 8D 4D 40 48 3B C8 73 47 49 8B 4E 08 48 8D 55 40 48 3B CA 77 3A 48 8D 75 40 \
                  48 2B F1 48 C1 FE 02 49 3B 46 18 75 0D BA 01 00 00 00 49 8B CE E8",
        resolve: Resolve::Relative(80, 84),
    },
    Site {
        name: GIVE_FIXED,
        pattern: "40 55 56 57 48 83 EC 30 48 C7 44 24 20 FE FF FF FF 48 89 5C 24 50 0F B6 EA 48 8B F9 32 DB \
                  48 8B 05 ?? ?? ?? ?? 48 8B 70 40 48 85 F6 0F 84 ?? ?? ?? ?? 48 8D 44 24 60",
        resolve: Resolve::At(0),
    },
    // Another call in the results screen's function for Loghunt rewards.
    Site {
        name: REWARD_POPUP,
        pattern: "48 8D 54 24 30 48 8B 4B 08 E8 ?? ?? ?? ?? 4C 8D 44 24 30 48 8B 13 48 8B CF E8",
        resolve: Resolve::Relative(26, 30),
    },
    Site {
        name: CREATE_STEP,
        pattern: "48 83 C1 10 48 8D 54 24 60 E8 ?? ?? ?? ?? 4C 8B F0 48 8B 7B 50 48 3B 38",
        resolve: Resolve::Relative(10, 14),
    },
    Site {
        name: RUN_WINDOW,
        pattern: "4C 89 44 24 18 55 53 56 57 41 54 41 56 41 57 48 8B EC 48 83 EC 50 48 C7 45 D0 FE FF FF FF \
                  49 8B F0 4C 8B E2 48 8B F9 48 83 B9 30 01 00 00 00 0F 85 ?? ?? ?? ?? 48 83 B9 A8 00 00 00 00",
        resolve: Resolve::At(0),
    },
    // Just before the call, the new AP is worked out. That part is from The Grand Archives' table.
    Site {
        name: SET_HEALTH,
        pattern: "48 8B CB 8D 14 37 E8",
        resolve: Resolve::Relative(7, 11),
    },
    Site {
        name: NEW_GAME,
        pattern: "48 83 EC 28 E8 ?? ?? ?? ?? E8 ?? ?? ?? ?? 48 8B 0D ?? ?? ?? ?? 48 85 C9 75 2E \
                  48 8D 0D ?? ?? ?? ?? E8 ?? ?? ?? ?? 4C 8B C8 4C 8D 05 ?? ?? ?? ?? BA B4 00 00 00 \
                  48 8D 0D ?? ?? ?? ?? E8 ?? ?? ?? ?? 48 8B 0D ?? ?? ?? ?? E8 ?? ?? ?? ?? 85 C0 74 3F",
        resolve: Resolve::At(0),
    },
    Site {
        name: RESET_PLAYER,
        pattern: "48 8B C4 55 57 41 54 41 56 41 57 48 8D 68 A1 48 81 EC 00 01 00 00 48 C7 45 9F FE FF FF FF \
                  48 89 58 08 48 89 70 20 48 8B 05 ?? ?? ?? ?? 48 33 C4 48 89 45 2F 45 8B F0 48 8B FA 8B F1 F7 C1",
        resolve: Resolve::At(0),
    },
    Site {
        name: EQUIP,
        pattern: "48 89 5C 24 08 48 89 74 24 10 57 48 83 EC 50 8B DA 48 8B F9 48 8D 54 24 40 49 8B C8 41 8B F1 E8 \
                  ?? ?? ?? ?? 4C 8B C0 C6 44 24 30 00 8B 84 24 80 00 00 00 44 8B CE C6 44 24 28 01 8B D3 48 8B CF \
                  89 44 24 20 E8",
        resolve: Resolve::At(0),
    },
    // The call in a function that also takes a text to use if there is none.
    Site {
        name: LOOK_UP_TEXT,
        pattern: "40 53 48 83 EC 20 49 8B D9 45 8B C8 44 0F BF C2 33 D2 E8 ?? ?? ?? ?? 48 85 C0 48 0F 45 D8 48 8B C3 \
                  48 83 C4 20 5B C3",
        resolve: Resolve::Relative(19, 23),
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
    let mut found = search(module, |_| true);
    separate_announcer(&mut found);
    found
}

/// Searches it for one of them.
pub fn find(module: &GameModule, name: &str) -> Found {
    search(module, |site| site == name).remove(name).unwrap_or_default()
}

fn search(module: &GameModule, wanted: impl Fn(&str) -> bool) -> BTreeMap<&'static str, Found> {
    let sites: Vec<_> = SITES.iter().filter(|s| wanted(s.name)).collect();
    let mut found: BTreeMap<_, _> = sites.iter().map(|s| (s.name, Found::default())).collect();
    for range in &module.code {
        let code = GameModule::copy(range);
        for site in &sites {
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

/// `ANNOUNCE_ITEM` starts out with both add-item functions. They are neighbours, so keep the one
/// closest to `ADD_ITEM` that is not `ADD_ITEM` itself.
fn separate_announcer(found: &mut BTreeMap<&'static str, Found>) {
    const NEAR: u64 = 0x1000;
    let add_item = found.get(ADD_ITEM).and_then(Found::unique);
    if let Some(announcer) = found.get_mut(ANNOUNCE_ITEM) {
        let distance = |t: &u64| add_item.map_or(u64::MAX, |a| a.abs_diff(*t));
        announcer.targets.retain(|t| (1..NEAR).contains(&distance(t)));
        announcer.targets.sort_by_key(distance);
        announcer.targets.truncate(1);
    }
}

/// Starts of the functions that call `target` directly.
pub fn callers(module: &GameModule, target: u64) -> BTreeSet<u64> {
    let calls = module.code.iter().flat_map(|range| {
        let code = GameModule::copy(range);
        let calls_target = |at: &usize| {
            let to = relative_target(&code, at + 1, at + 5).and_then(|o| range.start.checked_add_signed(o));
            to == Some(target)
        };
        let places: Vec<_> = memchr::memchr_iter(0xE8, &code).filter(calls_target).collect();
        places.into_iter().map(|at| range.start + at as u64)
    });
    calls.filter_map(|at| Some(bounds(module, at)?.start)).collect()
}

/// Starts of the functions whose code refers to one of these addresses in the game's data.
pub fn users(module: &GameModule, addresses: &[u64]) -> BTreeSet<u64> {
    let mut places = Vec::new();
    for range in &module.code {
        let code = GameModule::copy(range);
        for (at, operand) in code.windows(4).enumerate() {
            let end = range.start + at as u64 + 4;
            let to =
                end.wrapping_add_signed(i32::from_le_bytes([operand[0], operand[1], operand[2], operand[3]]).into());
            if addresses.contains(&to) {
                places.push(end - 4);
            }
        }
    }
    places
        .into_iter()
        .filter_map(|at| Some(bounds(module, at)?.start))
        .collect()
}

/// Functions whose code has one of these numbers in it, and places in the game's data that hold one,
/// for each number that has any.
pub fn constants(module: &GameModule, numbers: &BTreeSet<i32>) -> BTreeMap<i32, (BTreeSet<u64>, Vec<u64>)> {
    let mut found: BTreeMap<_, (BTreeSet<_>, Vec<_>)> = BTreeMap::new();
    let (Some(least), Some(most)) = (numbers.first(), numbers.last()) else {
        return found;
    };
    let wanted = |bytes: &[u8]| {
        let number = i32::from_le_bytes(bytes.try_into().ok()?);
        ((least..=most).contains(&&number) && numbers.contains(&number)).then_some(number)
    };
    for range in &module.code {
        let code = GameModule::copy(range);
        let hits = code.windows(4).enumerate().filter_map(|(at, w)| Some((at, wanted(w)?)));
        for (at, number) in hits {
            if let Some(function) = bounds(module, range.start + at as u64) {
                found.entry(number).or_default().0.insert(function.start);
            }
        }
    }
    for range in &module.data {
        let data = GameModule::copy(range);
        let hits = data.chunks(4).enumerate().filter_map(|(i, w)| Some((i, wanted(w)?)));
        for (i, number) in hits {
            found.entry(number).or_default().1.push(range.start + 4 * i as u64);
        }
    }
    found
}

/// Places in the game's data with this text, as the game's menus have it.
pub fn texts(module: &GameModule, text: &str) -> Vec<u64> {
    let wanted: Vec<_> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    let find = |range: &std::ops::Range<u64>| {
        let data = GameModule::copy(range);
        let hits: Vec<_> = memchr::memmem::find_iter(&data, &wanted).collect();
        let start = range.start;
        hits.into_iter().map(move |at| start + at as u64)
    };
    module.data.iter().flat_map(find).collect()
}

/// Places in the game's data that hold this address.
pub fn pointers(module: &GameModule, address: u64) -> Vec<u64> {
    let mut found = Vec::new();
    for range in &module.data {
        let data = GameModule::copy(range);
        let words = data.as_chunks::<8>().0.iter().enumerate();
        let hits = words.filter(|(_, word)| u64::from_le_bytes(**word) == address);
        found.extend(hits.map(|(i, _)| range.start + 8 * i as u64));
    }
    found
}

/// Names of the game's singletons and the addresses of the pointers to them.
/// Incomplete until the game has set up its reflection data.
pub fn singletons() -> BTreeMap<String, u64> {
    from_singleton::map()
        .iter()
        .map(|(name, ptr)| (name.clone(), ptr.as_ptr() as u64))
        .collect()
}
