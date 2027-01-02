//! `ac6-roguelike.ini`. The file that comes with the mod says which settings there are, and their defaults.

use crate::pause::PauseButton;
use crate::pool::Balance;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// What the pause button does during missions and arena fights.
    pub pause_button: PauseButton,
    /// A death also resets chests and the progress that outlasts the story.
    pub wipe_ng_plus_progress: bool,
    pub rewards: Rewards,
    /// Writes `ac6-roguelike.log`. The developer build does in any case.
    pub log: bool,
    /// Turns on the testing keys, F1 to F4 and F9.
    pub debug_keys: bool,
    /// Opens OS Tuning, the arena with every opponent, and the replay of every mission, from the first visit to the
    /// garage.
    pub unlock_all: bool,
    #[cfg(feature = "diagnostics")]
    pub diagnostics: Diagnostics,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rewards {
    /// Parts for each story mission won, except the first.
    pub parts_per_mission: u32,
    /// For each chest with a part in it.
    pub parts_per_chest: u32,
    /// For each Loghunt reward that is a part.
    pub parts_per_loghunt_reward: u32,
    /// For each arena opponent that gives a part in the unmodded game.
    pub parts_per_arena_reward: u32,
    pub balance: Balance,
}

/// What to record, for developers.
#[cfg(feature = "diagnostics")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Diagnostics {
    /// Hook more of the game's functions, to log where items and menus come from.
    pub hook_grants: bool,
    /// Save the machine code of functions next to the log.
    pub save_code: bool,
    /// Save the scripts and state machines of each mission visited next to the log.
    pub save_scripts: bool,
}

#[cfg(not(feature = "diagnostics"))]
const SHIPPED: &str = include_str!("../../../dist/ac6-roguelike.ini");
#[cfg(feature = "diagnostics")]
const SHIPPED: &str = include_str!("../../../dist/ac6-roguelike-dev.ini");

/// What the player's `.ini` says.
#[derive(Debug)]
pub struct Ini {
    /// Whatever is missing or makes no sense has its default.
    pub config: Config,
    /// What does not fit this version, for the log.
    pub changes: Vec<String>,
    /// If there is any of that, what to write in place of the file: the shipped one with the player's valid values.
    pub repaired: Option<String>,
}

impl Ini {
    pub fn read(text: &str) -> Self {
        let (mut own, mut changes) = (BTreeMap::new(), Vec::new());
        for line in lines(text.trim_start_matches('\u{feff}')) {
            match line {
                Line::Setting(name, value) => {
                    own.insert(name, value);
                }
                Line::Stray(text) => changes.push(format!("\"{text}\" is not a setting")),
                Line::Other(_) => {}
            }
        }
        let shipped = lines(SHIPPED).filter_map(|line| match line {
            Line::Setting(name, value) => Some((name, value)),
            _ => None,
        });
        let values = shipped.collect();
        let mut settings = Settings { own, values, changes };
        let config = Config::take(&mut settings);

        let Settings {
            own,
            values,
            mut changes,
        } = settings;
        changes.extend(
            own.iter()
                .map(|((section, key), value)| format!("[{section}] {key} = {value} is unknown")),
        );
        let repaired = (!changes.is_empty()).then(|| {
            let line = |line: Line<'_>| match line {
                Line::Setting(name, _) => format!("{} = {}\n", name.1, values[&name]),
                Line::Stray(text) | Line::Other(text) => format!("{text}\n"),
            };
            lines(SHIPPED).map(line).collect()
        });
        Self {
            config,
            changes,
            repaired,
        }
    }
}

/// Section and key, in lower case.
type Name = (String, String);

enum Line<'a> {
    Setting(Name, &'a str),
    /// Neither a setting nor anything else that belongs there.
    Stray(&'a str),
    /// A section, a comment or nothing.
    Other(&'a str),
}

fn lines(text: &str) -> impl Iterator<Item = Line<'_>> {
    let mut section = String::new();
    text.lines().map(move |raw| {
        let line = raw.split([';', '#']).next().unwrap_or("").trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_ascii_lowercase();
        } else if let Some((key, value)) = line.split_once('=') {
            return Line::Setting((section.clone(), key.trim().to_ascii_lowercase()), value.trim());
        } else if !line.is_empty() {
            return Line::Stray(line);
        }
        Line::Other(raw)
    })
}

struct Settings<'a> {
    /// The player's, as far as they were not taken yet.
    own: BTreeMap<Name, &'a str>,
    /// Those that count: the defaults at first.
    values: BTreeMap<Name, &'a str>,
    changes: Vec<String>,
}

impl Settings<'_> {
    /// The player's value, or else the default.
    fn take<T>(&mut self, section: &str, key: &str, read: fn(&str) -> Result<T, &'static str>) -> T {
        let name = (section.to_owned(), key.to_owned());
        let default = self.values[&name];
        let problem = match self.own.remove(&name) {
            Some(own) => match read(own) {
                Ok(value) => {
                    self.values.insert(name, own);
                    return value;
                }
                Err(e) => format!("= {own} is {e}"),
            },
            None => "was missing".to_owned(),
        };
        self.changes.push(format!("[{section}] {key} {problem}, now {default}"));
        read(default).unwrap_or_else(|e| panic!("{key} in the shipped file is {e}"))
    }
}

impl Config {
    fn take(ini: &mut Settings<'_>) -> Self {
        Self {
            pause_button: ini.take("gameplay", "pause_button", pause_button),
            wipe_ng_plus_progress: ini.take("gameplay", "wipe_ng_plus_progress", boolean),
            rewards: Rewards {
                parts_per_mission: ini.take("rewards", "parts_per_mission", number),
                parts_per_chest: ini.take("rewards", "parts_per_chest", number),
                parts_per_loghunt_reward: ini.take("rewards", "parts_per_loghunt_reward", number),
                parts_per_arena_reward: ini.take("rewards", "parts_per_arena_reward", number),
                balance: Balance {
                    percent: ini.take("rewards", "balance_slots", percent),
                    ignore_starting_parts: ini.take("rewards", "ignore_starting_parts", boolean),
                },
            },
            log: ini.take("debug", "log", boolean),
            debug_keys: ini.take("debug", "keys", boolean),
            unlock_all: ini.take("debug", "unlock_all", boolean),
            #[cfg(feature = "diagnostics")]
            diagnostics: Diagnostics {
                hook_grants: ini.take("diagnostics", "hook_grants", boolean),
                save_code: ini.take("diagnostics", "save_code", boolean),
                save_scripts: ini.take("diagnostics", "save_scripts", boolean),
            },
        }
    }
}

/// The text of a file in UTF-8, or in UTF-16, which some editors on Windows call Unicode. That starts with a mark.
pub fn decode(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<_> = rest.as_chunks::<2>().0.iter().map(|pair| unit(*pair)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn boolean(v: &str) -> Result<bool, &'static str> {
    match v.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Ok(true),
        "false" | "no" | "off" | "0" => Ok(false),
        _ => Err("not true or false"),
    }
}

fn number(v: &str) -> Result<u32, &'static str> {
    v.parse().map_err(|_| "not a whole number")
}

fn percent(v: &str) -> Result<u32, &'static str> {
    let percent = number(v).ok().filter(|n| *n <= 100);
    percent.ok_or("not a whole number from 0 to 100")
}

fn pause_button(v: &str) -> Result<PauseButton, &'static str> {
    match v.to_ascii_lowercase().as_str() {
        "nothing" => Ok(PauseButton::Nothing),
        "photo_mode" => Ok(PauseButton::PhotoMode),
        "pause_menu" => Ok(PauseButton::PauseMenu),
        _ => Err("not nothing, photo_mode or pause_menu"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The settings, and what was wrong apart from missing ones.
    fn read(text: &str) -> (Config, Vec<String>) {
        let mut ini = Ini::read(text);
        ini.changes.retain(|c| !c.contains("was missing"));
        (ini.config, ini.changes)
    }

    fn defaults() -> Config {
        Ini::read("").config
    }

    #[test]
    fn the_shipped_ini_is_complete() {
        let ini = Ini::read(SHIPPED);
        assert_eq!(ini.changes, Vec::<String>::new());
        assert_eq!((ini.config, ini.repaired), (defaults(), None));
        assert_eq!(Ini::read("").repaired.as_deref(), Some(SHIPPED));
    }

    #[test]
    fn the_one_for_developers_only_adds_to_the_public_one() {
        let without_values = |text: &str| -> Vec<String> {
            let line = |line: Line<'_>| match line {
                Line::Setting(name, _) => name.1,
                Line::Stray(text) | Line::Other(text) => text.to_owned(),
            };
            lines(text).map(line).collect()
        };
        let public = without_values(include_str!("../../../dist/ac6-roguelike.ini"));
        let developers = without_values(include_str!("../../../dist/ac6-roguelike-dev.ini"));
        assert_eq!(developers[..public.len()], public);
        assert_eq!(developers[public.len()..][..2], ["", "[diagnostics]"]);
    }

    #[test]
    fn repairs_an_old_ini() {
        // Everything is there except for the two settings that are new or changed.
        let old = SHIPPED
            .replace("ignore_starting_parts = true\n", "weapon_odds = 40\n")
            .replace("balance_slots = 50", "balance_slots = true")
            .replace("parts_per_chest = 1", "Parts_Per_Chest=3 ; my own")
            .replace("wipe_ng_plus_progress = false", "wipe_ng_plus_progress = yes");
        let ini = Ini::read(&old);
        assert_eq!(
            ini.changes,
            [
                "[rewards] balance_slots = true is not a whole number from 0 to 100, now 50",
                "[rewards] ignore_starting_parts was missing, now true",
                "[rewards] weapon_odds = 40 is unknown",
            ]
        );
        let repaired = ini.repaired.unwrap();
        let expected = SHIPPED
            .replace("parts_per_chest = 1", "parts_per_chest = 3")
            .replace("wipe_ng_plus_progress = false", "wipe_ng_plus_progress = yes");
        assert_eq!(repaired, expected);

        let again = Ini::read(&repaired);
        assert_eq!((again.config, again.repaired), (ini.config, None));
        assert_eq!(again.config.rewards.parts_per_chest, 3);
        assert!(again.config.wipe_ng_plus_progress);
    }

    #[test]
    fn a_complete_ini_is_left_alone() {
        let own = format!("; my notes\r\n{}", SHIPPED.replace("log = true", "LOG=no # quiet"));
        let ini = Ini::read(&own);
        assert!(!ini.config.log);
        assert_eq!(ini.repaired, None);
    }

    #[test]
    fn reads_every_encoding() {
        let text = "\u{feff}[rewards]\r\nparts_per_chest = 3 ; \u{90e8}\u{54c1}";
        let little: Vec<_> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let big: Vec<_> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for bytes in [text.as_bytes(), &little, &big] {
            let (cfg, wrong) = read(&decode(bytes));
            assert_eq!((cfg.rewards.parts_per_chest, wrong.len()), (3, 0), "{bytes:x?}");
        }
    }

    #[test]
    fn reads_values_and_reports_bad_lines() {
        let (cfg, wrong) = read(
            "\u{feff}[Gameplay]\r\nwipe_ng_plus_progress=Yes\nnope\n[Debug]\r\nLog = off ; comment\r\nkeys=1\nunlock_all=on\n[other]\na=1",
        );
        assert!(!cfg.log && cfg.wipe_ng_plus_progress);
        assert!(cfg.debug_keys && cfg.unlock_all);
        assert_eq!(wrong, ["\"nope\" is not a setting", "[other] a = 1 is unknown"]);
    }

    #[cfg(feature = "diagnostics")]
    #[test]
    fn reads_the_settings_for_developers() {
        let (cfg, wrong) = read("[Diagnostics]\nHook_Grants = off ; comment\nsave_code=0");
        assert_eq!(wrong, Vec::<String>::new());
        assert!(!cfg.diagnostics.hook_grants && !cfg.diagnostics.save_code && cfg.diagnostics.save_scripts);
    }

    #[test]
    fn the_pause_button_has_three_uses() {
        let read = |value: &str| read(&format!("[gameplay]\npause_button = {value}"));
        for (value, expected) in [
            ("nothing", PauseButton::Nothing),
            ("Photo_Mode", PauseButton::PhotoMode),
            ("pause_menu", PauseButton::PauseMenu),
        ] {
            let (cfg, wrong) = read(value);
            assert_eq!((cfg.pause_button, wrong.len()), (expected, 0), "{value}");
        }
        let (cfg, wrong) = read("true");
        assert_eq!((cfg.pause_button, wrong.len()), (defaults().pause_button, 1));
    }

    #[test]
    fn settings_of_older_versions_are_reported() {
        let old = "[gameplay]\nblock_pause_menu = false\nlock_menus = false\n[diagnostics]\npoll_interval_ms = 50";
        let (cfg, wrong) = read(old);
        assert_eq!((cfg, wrong.len()), (defaults(), 3));
    }

    #[test]
    fn rewards_take_any_whole_number() {
        let (cfg, wrong) = read(
            "[rewards]\nparts_per_mission = 5000\nparts_per_chest=0\nparts_per_loghunt_reward=20\nparts_per_arena_reward=7\nbalance_slots = 100\nignore_starting_parts = false",
        );
        assert_eq!(wrong, Vec::<String>::new());
        let expected = Rewards {
            parts_per_mission: 5000,
            parts_per_chest: 0,
            parts_per_loghunt_reward: 20,
            parts_per_arena_reward: 7,
            balance: Balance {
                percent: 100,
                ignore_starting_parts: false,
            },
        };
        assert_eq!(cfg.rewards, expected);
    }

    #[test]
    fn senseless_rewards_become_the_defaults() {
        let (cfg, wrong) = read("[rewards]\nparts_per_mission = -1\nbalance_slots = 101");
        assert_eq!((cfg.rewards, wrong.len()), (defaults().rewards, 2));
    }
}
