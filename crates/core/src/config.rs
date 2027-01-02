//! `ac6-roguelike.ini`.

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

impl Default for Rewards {
    fn default() -> Self {
        Self {
            parts_per_mission: 1,
            parts_per_chest: 1,
            parts_per_loghunt_reward: 1,
            parts_per_arena_reward: 1,
            balance: Balance::default(),
        }
    }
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

impl Default for Config {
    fn default() -> Self {
        Self {
            pause_button: PauseButton::default(),
            wipe_ng_plus_progress: false,
            rewards: Rewards::default(),
            log: true,
            debug_keys: false,
            unlock_all: false,
            #[cfg(feature = "diagnostics")]
            diagnostics: Diagnostics {
                hook_grants: true,
                save_code: true,
                save_scripts: true,
            },
        }
    }
}

/// An `.ini` with every setting and its default.
#[cfg(not(feature = "diagnostics"))]
const COMPLETE: &str = include_str!("../../../dist/ac6-roguelike.ini");
#[cfg(feature = "diagnostics")]
const COMPLETE: &str = concat!(
    include_str!("../../../dist/ac6-roguelike.ini"),
    include_str!("../../../dist/diagnostics.ini")
);

/// What an `.ini` says.
#[derive(Debug)]
pub struct Ini {
    /// Whatever is missing or makes no sense has its default.
    pub config: Config,
    /// What is wrong with the file, for the log.
    pub problems: Vec<String>,
    /// What to write in its place if something is wrong: the same settings, with nothing missing and nothing unknown.
    pub repaired: Option<String>,
}

impl Ini {
    pub fn read(text: &str) -> Self {
        let (config, mut problems, valid) = Config::parse(text);
        let (complete, missing) = complete(&valid);
        problems.extend(missing);
        Self {
            config,
            repaired: (!problems.is_empty()).then_some(complete),
            problems,
        }
    }
}

/// Values by section and key.
type Values = BTreeMap<(String, String), String>;

/// A complete `.ini` with these values. Also tells which settings are not among them and have their default.
fn complete(values: &Values) -> (String, Vec<String>) {
    let (mut text, mut missing, mut current) = (String::new(), Vec::new(), String::new());
    for raw in COMPLETE.lines() {
        let line = content(raw);
        current = section(line).unwrap_or(current);
        if let Some((key, default)) = setting(line) {
            let name = (current.clone(), key);
            let value = values.get(&name).map_or(default, String::as_str);
            text += &format!("{} = {value}", name.1);
            if !values.contains_key(&name) {
                missing.push(format!("using the default: [{}] {} = {default}", name.0, name.1));
            }
        } else {
            text += raw;
        }
        text.push('\n');
    }
    (text, missing)
}

/// A line without its comment.
fn content(line: &str) -> &str {
    line.split([';', '#']).next().unwrap_or("").trim()
}

fn section(line: &str) -> Option<String> {
    let name = line.strip_prefix('[')?.strip_suffix(']')?;
    Some(name.trim().to_ascii_lowercase())
}

fn setting(line: &str) -> Option<(String, &str)> {
    let (key, value) = line.split_once('=')?;
    Some((key.trim().to_ascii_lowercase(), value.trim()))
}

impl Config {
    /// Returns what is wrong with the lines that were ignored, and the values of the others.
    fn parse(text: &str) -> (Self, Vec<String>, Values) {
        let (mut cfg, mut problems, mut valid) = (Self::default(), Vec::new(), Values::new());
        let mut current = String::new();
        for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = content(raw);
            if line.is_empty() {
                continue;
            }
            if let Some(name) = section(line) {
                current = name;
                continue;
            }
            let problem = match setting(line) {
                Some((key, value)) => match cfg.set(&current, &key, value) {
                    Ok(()) => {
                        valid.insert((current.clone(), key), value.to_owned());
                        continue;
                    }
                    Err(e) => format!("{e}: [{current}] {key} = {value}"),
                },
                None => format!("not a setting: {line}"),
            };
            problems.push(format!("ini line {}: {problem}", i + 1));
        }
        (cfg, problems, valid)
    }

    fn set(&mut self, section: &str, key: &str, value: &str) -> Result<(), &'static str> {
        let r = &mut self.rewards;
        match (section, key) {
            #[cfg(feature = "diagnostics")]
            ("diagnostics", "hook_grants") => self.diagnostics.hook_grants = boolean(value)?,
            #[cfg(feature = "diagnostics")]
            ("diagnostics", "save_code") => self.diagnostics.save_code = boolean(value)?,
            #[cfg(feature = "diagnostics")]
            ("diagnostics", "save_scripts") => self.diagnostics.save_scripts = boolean(value)?,
            ("debug", "log") => self.log = boolean(value)?,
            ("debug", "keys") => self.debug_keys = boolean(value)?,
            ("debug", "unlock_all") => self.unlock_all = boolean(value)?,
            ("gameplay", "pause_button") => self.pause_button = pause_button(value)?,
            ("gameplay", "wipe_ng_plus_progress") => self.wipe_ng_plus_progress = boolean(value)?,
            ("rewards", "parts_per_mission") => r.parts_per_mission = number(value)?,
            ("rewards", "parts_per_chest") => r.parts_per_chest = number(value)?,
            ("rewards", "parts_per_loghunt_reward") => r.parts_per_loghunt_reward = number(value)?,
            ("rewards", "parts_per_arena_reward") => r.parts_per_arena_reward = number(value)?,
            ("rewards", "balance_slots") => r.balance.percent = percent(value)?,
            ("rewards", "ignore_starting_parts") => r.balance.ignore_starting_parts = boolean(value)?,
            _ => return Err("unknown setting"),
        }
        Ok(())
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

    /// The settings, and what is wrong with the lines.
    fn parse(text: &str) -> (Config, Vec<String>) {
        let (cfg, problems, _) = Config::parse(text);
        (cfg, problems)
    }

    #[test]
    fn shipped_ini_is_the_defaults() {
        let ini = Ini::read(COMPLETE);
        assert_eq!(ini.problems, Vec::<String>::new());
        assert_eq!((ini.config, ini.repaired), (Config::default(), None));
    }

    #[cfg(feature = "diagnostics")]
    #[test]
    fn reads_the_settings_for_developers() {
        let (cfg, problems) = parse("[Diagnostics]\nHook_Grants = off ; comment\nsave_code=0");
        assert_eq!(problems, Vec::<String>::new());
        assert!(!cfg.diagnostics.hook_grants && !cfg.diagnostics.save_code && cfg.diagnostics.save_scripts);
    }

    #[test]
    fn an_empty_ini_becomes_the_shipped_one() {
        assert_eq!(Ini::read("").repaired.as_deref(), Some(COMPLETE));
    }

    #[test]
    fn repairs_an_old_ini() {
        // Everything is there except for the two settings that are new or changed.
        let old = COMPLETE
            .replace("ignore_starting_parts = true\n", "weapon_odds = 40\n")
            .replace("balance_slots = 50", "balance_slots = true")
            .replace("parts_per_chest = 1", "Parts_Per_Chest=3 ; my own")
            .replace("keys = false", "keys = on");
        let ini = Ini::read(&old);
        let problems: Vec<_> = ini
            .problems
            .iter()
            .map(|p| p.split_once(": ").map_or("", |(_, problem)| problem))
            .collect();
        assert_eq!(
            problems,
            [
                "not a whole number from 0 to 100: [rewards] balance_slots = true",
                "unknown setting: [rewards] weapon_odds = 40",
                "[rewards] balance_slots = 50",
                "[rewards] ignore_starting_parts = true",
            ]
        );
        let repaired = ini.repaired.unwrap();
        let expected = COMPLETE
            .replace("parts_per_chest = 1", "parts_per_chest = 3")
            .replace("keys = false", "keys = on");
        assert_eq!(repaired, expected);

        let again = Ini::read(&repaired);
        assert_eq!((again.config, again.repaired), (ini.config, None));
        assert_eq!(again.config.rewards.parts_per_chest, 3);
        assert!(again.config.debug_keys);
    }

    #[test]
    fn a_complete_ini_is_left_alone() {
        let own = format!("; my notes\r\n{}", COMPLETE.replace("log = true", "LOG=no # quiet"));
        let ini = Ini::read(&own);
        assert!(!ini.config.log);
        assert_eq!(ini.repaired, None);
    }

    #[test]
    fn reads_values_and_reports_bad_lines() {
        let (cfg, warnings) = parse(
            "\u{feff}[Gameplay]\r\nwipe_ng_plus_progress=Yes\nnope\n[Debug]\r\nLog = off ; comment\r\nkeys=1\nunlock_all=on\n[other]\na=1",
        );
        assert!(!cfg.log && cfg.wipe_ng_plus_progress);
        assert!(cfg.debug_keys && cfg.unlock_all);
        assert_eq!(warnings.len(), 2);
    }

    #[test]
    fn the_pause_button_has_three_uses() {
        let read = |value: &str| parse(&format!("[gameplay]\npause_button = {value}"));
        for (value, expected) in [
            ("nothing", PauseButton::Nothing),
            ("Photo_Mode", PauseButton::PhotoMode),
            ("pause_menu", PauseButton::PauseMenu),
        ] {
            let (cfg, warnings) = read(value);
            assert_eq!((cfg.pause_button, warnings.len()), (expected, 0), "{value}");
        }
        let (cfg, warnings) = read("true");
        assert_eq!((cfg.pause_button, warnings.len()), (PauseButton::Nothing, 1));
    }

    #[test]
    fn settings_of_older_versions_are_reported() {
        let old = "[gameplay]\nblock_pause_menu = false\nlock_menus = false\n[diagnostics]\npoll_interval_ms = 50";
        let (cfg, warnings) = parse(old);
        assert_eq!((cfg, warnings.len()), (Config::default(), 3));
    }

    #[test]
    fn rewards_take_any_whole_number() {
        let (cfg, warnings) = parse(
            "[rewards]\nparts_per_mission = 5000\nparts_per_chest=0\nparts_per_loghunt_reward=20\nparts_per_arena_reward=7\nbalance_slots = 100\nignore_starting_parts = false",
        );
        assert_eq!(warnings, Vec::<String>::new());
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
        let (cfg, warnings) = parse("[rewards]\nparts_per_mission = -1\nbalance_slots = 101\nbalance_slots = false");
        assert_eq!((cfg.rewards, warnings.len()), (Rewards::default(), 3));
    }
}
