//! Finds the game's functions and global objects.

use crate::extent::bounds;
use crate::module::GameModule;
use ac6rl_core::pattern::{Pattern, relative_target};
use ac6rl_core::photo;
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
    /// Where it is on 1.09.1, if the pattern can match others like it too. Counts from the start of the executable.
    known: Option<u64>,
}

pub const ADD_ITEM: &str = "AddItem";
pub const ANNOUNCE_ITEM: &str = "AddItemAnnounced";
#[cfg(feature = "diagnostics")]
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
/// Lists the parts that belong to a DLC.
pub const DLC_PARTS: &str = "DlcParts";
/// Makes the menu step that shows large popups for new parts.
pub const REWARD_POPUP: &str = "RewardPopup";
#[cfg(feature = "diagnostics")]
pub const CREATE_STEP: &str = "CreateMenuStep";
/// Runs a menu step that consists of an open window.
pub const RUN_WINDOW: &str = "RunWindow";
/// Puts a menu in line to be opened.
#[cfg(feature = "diagnostics")]
pub const REQUEST_MENU: &str = "RequestMenu";
/// Where the game looks at the flag that asks for photo mode.
pub const START_PHOTO: &str = "StartPhotoMode";
pub const SET_HEALTH: &str = "SetHealth";
#[cfg(feature = "diagnostics")]
pub const NEW_GAME: &str = "NewGame";
/// Clears everything a save holds besides the player: arena, Loghunt and so on.
pub const CLEAR_PROGRESS: &str = "ClearProgress";
pub const RESET_PLAYER: &str = "ResetPlayer";
/// Puts a part in a slot of the AC, or nothing.
pub const EQUIP: &str = "EquipPart";
pub const REMOVE_ITEM: &str = "RemoveItem";
#[cfg(feature = "diagnostics")]
pub const NEW_ENTRY: &str = "NewInventoryEntry";
/// `bool (int opponent)`. Whether the player has beaten this arena opponent.
#[cfg(feature = "diagnostics")]
pub const IS_BEATEN: &str = "IsOpponentBeaten";
/// `bool (u8 kind, int row)`. Whether the condition in this row is met, of one of the `UnlockParam_…` tables.
#[cfg(feature = "diagnostics")]
pub const IS_UNLOCKED: &str = "IsUnlocked";
/// `(u8 kind)`. Gets what decides which entries of a menu or list are unlocked, for one of the `UnlockParam_…` tables.
#[cfg(feature = "diagnostics")]
pub const GET_UNLOCKS: &str = "GetUnlocks";
/// Three functions of the window with the arena's opponents, see `arena`.
pub const SHOW_OPPONENT: &str = "ShowOpponent";
pub const SELECTED_OPPONENT: &str = "SelectedOpponent";
pub const OPPONENT_LOOK: &str = "OpponentLook";
/// Opens the menu with a list of missions, and makes room in such a list, see `replay`.
pub const MISSION_MENU: &str = "MissionMenu";
pub const GROW_LIST: &str = "GrowList";
pub const EVENT_FLAG_MAN: &str = "EventFlagMan";
pub const GAME_DATA_MAN: &str = "GameDataMan";

/// What the mod needs. The first patterns were published by the Archipelago mod and The Grand Archives' table.
const SITES: &[Site] = &[
    Site {
        name: EVENT_FLAG_MAN,
        pattern: "48 8B 35 ?? ?? ?? ?? 83 F8 FF 0F 44 C1",
        resolve: Resolve::Relative(3, 7),
        known: None,
    },
    Site {
        name: GAME_DATA_MAN,
        pattern: "?? 8B 05 ?? ?? ?? ?? ?? 85 C0 ?? ?? ?? 8B 40 ?? C3",
        resolve: Resolve::Relative(3, 7),
        known: None,
    },
    // Matches just before a call to AddItem: E8 at +16.
    Site {
        name: ADD_ITEM,
        pattern: "?? 89 ?? ?? 8B ?? ?? 89 ?? ?? 8B D7 ?? 8D ?? ?? E8",
        resolve: Resolve::Relative(17, 21),
        known: None,
    },
    Site {
        name: REMOVE_ITEM,
        pattern: "?? 83 EC ?? 8B F2 ?? 8B E9 ?? 85 C0 74",
        resolve: Resolve::At(-8),
        known: Some(0x47_5150),
    },
    // The two callers that pass an add-item function on: the shop's, and the one for rewards.
    Site {
        name: ANNOUNCE_ITEM,
        pattern: "4C 8D 05 ?? ?? ?? ?? 8B D3 48 8D 4C 24 48 E8 ?? ?? ?? ?? 84 C0 74",
        resolve: Resolve::Relative(3, 7),
        known: None,
    },
    Site {
        name: EMPTY_CHEST,
        pattern: "4C 8B DC 55 41 57 49 8D 6B A1 48 81 EC C8 00 00 00 8B 02 4C 8B F9 85 C0 0F 84 ?? ?? ?? ?? \
                  49 89 5B 08",
        resolve: Resolve::At(0),
        known: None,
    },
    Site {
        name: SHOW_OPPONENT,
        pattern: "48 8D 8F A8 14 00 00 E8 ?? ?? ?? ?? 48 8D 8F F0 14 00 00 0F B6 D3 E8",
        resolve: Resolve::At(-0x5C),
        known: None,
    },
    Site {
        name: SELECTED_OPPONENT,
        pattern: "48 81 C1 F0 04 00 00 E8 ?? ?? ?? ?? 4C 8B 87 E8 0C 00 00 4C 2B 87 E0 0C 00 00",
        resolve: Resolve::At(-0x2B),
        known: None,
    },
    Site {
        name: OPPONENT_LOOK,
        pattern: "84 C0 74 0E 48 C7 03 04 00 00 00 33 FF E9 ?? ?? ?? ?? 48 8B 0F E8 ?? ?? ?? ?? 84 C0 74 0B \
                  48 C7 03 03 00 00 00",
        resolve: Resolve::At(-0x2A),
        known: None,
    },
    Site {
        name: MISSION_MENU,
        pattern: "44 89 7C 24 58 49 8B 38 48 8B 47 28 48 39 47 20 0F 85 ?? ?? ?? ?? 45 33 C0 41 8D 57 03 48 8D 4C 24 38 \
                  E8",
        resolve: Resolve::At(-0x5F),
        known: Some(0x102_8B10),
    },
    // A call in the function that lists the missions for training.
    Site {
        name: GROW_LIST,
        pattern: "8B 6B 08 89 6C 24 68 48 8B 46 10 48 8D 4C 24 68 48 3B C8 73 41 48 8B 4E 08 48 8D 54 24 68 48 3B CA \
                  77 33 48 8D 6C 24 68 48 2B E9 48 C1 FD 02 48 3B 46 18 75 ?? BA 01 00 00 00 48 8B CE E8",
        resolve: Resolve::Relative(0x3E, 0x42),
        known: None,
    },
    // A call in the results screen's function for Loghunt rewards.
    Site {
        name: GIVE_LOGHUNT,
        pattern: "48 8B 48 40 E8 ?? ?? ?? ?? 90 48 8D 54 24 30 48 8B 4B 08 E8 ?? ?? ?? ?? 4C 8D 44 24 30 48 8B 13 \
                  48 8B CF E8",
        resolve: Resolve::Relative(5, 9),
        known: None,
    },
    // Two calls in the function that goes through them.
    Site {
        name: LOGHUNT_STATE,
        pattern: "48 8D 55 50 49 8B CF E8 ?? ?? ?? ?? 83 F8 01 0F 85 ?? ?? ?? ?? 48 8D 45 50 48 89 45 58 \
                  8B 45 40 89 45 50 BA 01 00 00 00 48 8D 4D 50 E8",
        resolve: Resolve::Relative(8, 12),
        known: None,
    },
    Site {
        name: LOGHUNT_GROW,
        pattern: "8B 45 40 89 45 50 BA 01 00 00 00 48 8D 4D 50 E8 ?? ?? ?? ?? 84 C0 0F 84 ?? ?? ?? ?? \
                  49 8B 46 10 48 8D 4D 40 48 3B C8 73 47 49 8B 4E 08 48 8D 55 40 48 3B CA 77 3A 48 8D 75 40 \
                  48 2B F1 48 C1 FE 02 49 3B 46 18 75 0D BA 01 00 00 00 49 8B CE E8",
        resolve: Resolve::Relative(80, 84),
        known: None,
    },
    Site {
        name: GIVE_FIXED,
        pattern: "40 55 56 57 48 83 EC 30 48 C7 44 24 20 FE FF FF FF 48 89 5C 24 50 0F B6 EA 48 8B F9 32 DB \
                  48 8B 05 ?? ?? ?? ?? 48 8B 70 40 48 85 F6 0F 84 ?? ?? ?? ?? 48 8D 44 24 60",
        resolve: Resolve::At(0),
        known: None,
    },
    // Its start, and where it loads the first of the C3 parts.
    Site {
        name: DLC_PARTS,
        pattern: "40 57 48 83 EC 50 48 C7 44 24 28 FE FF FF FF 48 89 5C 24 68 48 89 74 24 70 48 8B 05 ?? ?? ?? ?? \
                  ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? \
                  ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? \
                  ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? \
                  C7 44 24 20 01 00 00 00 83 3F 00 75 ?? BA AC F1 FA 02",
        resolve: Resolve::At(0),
        known: None,
    },
    // Another call in the results screen's function for Loghunt rewards.
    Site {
        name: REWARD_POPUP,
        pattern: "48 8D 54 24 30 48 8B 4B 08 E8 ?? ?? ?? ?? 4C 8D 44 24 30 48 8B 13 48 8B CF E8",
        resolve: Resolve::Relative(26, 30),
        known: None,
    },
    Site {
        name: RUN_WINDOW,
        pattern: "4C 89 44 24 18 55 53 56 57 41 54 41 56 41 57 48 8B EC 48 83 EC 50 48 C7 45 D0 FE FF FF FF \
                  49 8B F0 4C 8B E2 48 8B F9 48 83 B9 30 01 00 00 00 0F 85 ?? ?? ?? ?? 48 83 B9 A8 00 00 00 00",
        resolve: Resolve::At(0),
        known: Some(0xD6_1AF0),
    },
    Site {
        name: START_PHOTO,
        pattern: photo::START,
        resolve: Resolve::At(0),
        known: None,
    },
    // Just before the call, the new AP is worked out. That part is from The Grand Archives' table.
    Site {
        name: SET_HEALTH,
        pattern: "48 8B CB 8D 14 37 E8",
        resolve: Resolve::Relative(7, 11),
        known: None,
    },
    Site {
        name: CLEAR_PROGRESS,
        pattern: "48 83 EC 28 48 8B 05 ?? ?? ?? ?? 48 8B 08 48 85 C9 74 05 E8 ?? ?? ?? ?? 48 8B 0D ?? ?? ?? ?? \
                  48 85 C9 74 05 E8 ?? ?? ?? ?? 48 8D 4C 24 30 E8",
        resolve: Resolve::At(0),
        known: None,
    },
    Site {
        name: RESET_PLAYER,
        pattern: "48 8B C4 55 57 41 54 41 56 41 57 48 8D 68 A1 48 81 EC 00 01 00 00 48 C7 45 9F FE FF FF FF \
                  48 89 58 08 48 89 70 20 48 8B 05 ?? ?? ?? ?? 48 33 C4 48 89 45 2F 45 8B F0 48 8B FA 8B F1 F7 C1",
        resolve: Resolve::At(0),
        known: None,
    },
    Site {
        name: EQUIP,
        pattern: "48 89 5C 24 08 48 89 74 24 10 57 48 83 EC 50 8B DA 48 8B F9 48 8D 54 24 40 49 8B C8 41 8B F1 E8 \
                  ?? ?? ?? ?? 4C 8B C0 C6 44 24 30 00 8B 84 24 80 00 00 00 44 8B CE C6 44 24 28 01 8B D3 48 8B CF \
                  89 44 24 20 E8",
        resolve: Resolve::At(0),
        known: Some(0x46_E9F0),
    },
];

/// The ones that only tell developers more about the game.
#[cfg(feature = "diagnostics")]
const MORE_SITES: &[Site] = &[
    // Two calls in the function that empties a chest.
    Site {
        name: ADD_FROM_CHEST,
        pattern: "89 75 6F 8B D3 48 8D 4D 6F E8 ?? ?? ?? ?? 85 C0 74",
        resolve: Resolve::Relative(10, 14),
        known: None,
    },
    Site {
        name: CREATE_STEP,
        pattern: "48 83 C1 10 48 8D 54 24 60 E8 ?? ?? ?? ?? 4C 8B F0 48 8B 7B 50 48 3B 38",
        resolve: Resolve::Relative(10, 14),
        known: None,
    },
    Site {
        name: REQUEST_MENU,
        pattern: "4C 89 4C 24 20 48 89 54 24 10 55 56 57 41 56 41 57 48 81 EC A0 00 00 00 48 C7 44 24 40 FE FF FF FF \
                  48 89 9C 24 D0 00 00 00 4D 8B F1 49 8B D8 48 8B F2 48 8B E9 45 33 FF 44 89 7C 24 30 48 8B 0D",
        resolve: Resolve::At(0),
        known: Some(0xD8_35B0),
    },
    Site {
        name: NEW_GAME,
        pattern: "48 83 EC 28 E8 ?? ?? ?? ?? E8 ?? ?? ?? ?? 48 8B 0D ?? ?? ?? ?? 48 85 C9 75 2E \
                  48 8D 0D ?? ?? ?? ?? E8 ?? ?? ?? ?? 4C 8B C8 4C 8D 05 ?? ?? ?? ?? BA B4 00 00 00 \
                  48 8D 0D ?? ?? ?? ?? E8 ?? ?? ?? ?? 48 8B 0D ?? ?? ?? ?? E8 ?? ?? ?? ?? 85 C0 74 3F",
        resolve: Resolve::At(0),
        known: None,
    },
    Site {
        name: NEW_ENTRY,
        pattern: "48 8B C4 41 54 41 56 41 57 48 83 EC 50 48 C7 40 B8 FE FF FF FF 48 89 58 08 48 89 68 10 \
                  48 89 70 18 48 89 78 20 45 8B E1 45 8B F8 4C 8B F2 48 8B E9 80 BC 24 98 00 00 00 00 75 ?? \
                  80 B9 ?? ?? 00 00 00",
        resolve: Resolve::At(0),
        known: None,
    },
    Site {
        name: IS_BEATEN,
        pattern: "48 83 EC 28 48 8B 05 ?? ?? ?? ?? 8B D1 48 8B 48 58 48 85 C9 74 ?? E8 ?? ?? ?? ?? 84 C0",
        resolve: Resolve::At(0),
        known: None,
    },
    Site {
        name: IS_UNLOCKED,
        pattern: "48 89 5C 24 08 48 89 74 24 10 57 48 83 EC 20 8B F2 0F B6 D9 E8 ?? ?? ?? ?? 48 8B F8 48 85 C0 75 ?? \
                  44 0F B6 CB",
        resolve: Resolve::At(0),
        known: None,
    },
    Site {
        name: GET_UNLOCKS,
        pattern: "8B F9 B1 01 E8 ?? ?? ?? ?? 48 8B D8 48 85 C0 75 ?? 44 8D 48 01",
        resolve: Resolve::Relative(5, 9),
        known: None,
    },
];
#[cfg(not(feature = "diagnostics"))]
const MORE_SITES: &[Site] = &[];

#[derive(Clone, Debug, Default)]
pub struct Found {
    pub matches: usize,
    /// Distinct resolved addresses, in the order their matches appear.
    pub targets: Vec<u64>,
    /// Where it is on the version of the game that the mod was made for, if that was noted.
    known: Option<u64>,
}

impl Found {
    /// The target, if the pattern leaves no doubt about it, or if it is one of several where it is known to be.
    pub fn unique(&self) -> Option<u64> {
        match self.targets[..] {
            [one] => Some(one),
            _ => self.known.filter(|known| self.targets.contains(known)),
        }
    }

    /// The same for a function called `name`, or why it cannot be used.
    pub fn function(&self, module: &GameModule, name: &str) -> Result<u64, String> {
        let function = self.unique().filter(|f| module.is_code(*f));
        function.ok_or_else(|| format!("{name} was not found with certainty"))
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
    let sites: Vec<_> = SITES.iter().chain(MORE_SITES).filter(|s| wanted(s.name)).collect();
    let mut found: BTreeMap<_, _> = sites
        .iter()
        .map(|s| {
            let known = s.known.map(|at| module.base + at);
            let found = Found {
                known,
                ..Found::default()
            };
            (s.name, found)
        })
        .collect();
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
#[cfg(feature = "diagnostics")]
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

/// Places in the game's data with this text, as the game's menus have it.
#[cfg(feature = "diagnostics")]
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

/// Address of the pointer to one of the game's singletons. Some are unknown until the game has set up its reflection
/// data.
pub fn singleton(name: &str) -> Option<u64> {
    from_singleton::map().get(name).map(|slot| slot.as_ptr() as u64)
}

/// All that are known so far, by name.
#[cfg(feature = "diagnostics")]
pub fn singletons() -> BTreeMap<String, u64> {
    let all = from_singleton::map().iter();
    all.map(|(name, slot)| (name.clone(), slot.as_ptr() as u64)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_place_decides_between_several() {
        let unique = |targets: &[u64], known| {
            let found = Found {
                matches: targets.len(),
                targets: targets.to_vec(),
                known,
            };
            found.unique()
        };
        assert_eq!(unique(&[10], None), Some(10));
        assert_eq!(unique(&[10], Some(20)), Some(10), "another version of the game");
        assert_eq!(unique(&[10, 20], Some(20)), Some(20));
        assert_eq!(unique(&[10, 20], Some(30)), None);
        assert_eq!(unique(&[10, 20], None), None);
        assert_eq!(unique(&[], Some(20)), None);
    }
}
