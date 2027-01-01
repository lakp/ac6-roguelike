//! `ac6-roguelike.ini`.

use crate::pause::PauseButton;
use crate::pool::Odds;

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
    /// Keeps the shop, training and mission replay locked.
    pub lock_menus: bool,
    /// Opens OS Tuning and the arena, with every opponent, from the first visit to the garage.
    pub unlock_arena: bool,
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
    pub odds: Odds,
}

impl Default for Rewards {
    fn default() -> Self {
        Self {
            parts_per_mission: 1,
            parts_per_chest: 1,
            parts_per_loghunt_reward: 1,
            parts_per_arena_reward: 1,
            odds: Odds::default(),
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
            lock_menus: true,
            unlock_arena: false,
            #[cfg(feature = "diagnostics")]
            diagnostics: Diagnostics {
                hook_grants: true,
                save_code: true,
                save_scripts: true,
            },
        }
    }
}

impl Config {
    /// Parses INI text. Bad lines keep the default and are returned as warnings.
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut cfg = Self::default();
        let mut warnings = Vec::new();
        let mut section = String::new();
        for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = raw.split([';', '#']).next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name.trim().to_ascii_lowercase();
                continue;
            }
            let result = match line.split_once('=') {
                Some((k, v)) => cfg.set(&section, &k.trim().to_ascii_lowercase(), v.trim()),
                None => Err("expected key = value".to_owned()),
            };
            if let Err(e) = result {
                warnings.push(format!("ini line {}: {e}", i + 1));
            }
        }
        let odds = &mut cfg.rewards.odds;
        if (odds.weapon, odds.frame, odds.internal) == (0, 0, 0) {
            *odds = Odds {
                balance_slots: odds.balance_slots,
                ..Odds::default()
            };
            warnings
                .push("all odds are 0, using the defaults; to turn rewards off, set the numbers of parts to 0".into());
        }
        (cfg, warnings)
    }

    fn set(&mut self, section: &str, key: &str, value: &str) -> Result<(), String> {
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
            ("debug", "lock_menus") => self.lock_menus = boolean(value)?,
            ("debug", "unlock_arena") => self.unlock_arena = boolean(value)?,
            ("gameplay", "pause_button") => self.pause_button = pause_button(value)?,
            ("gameplay", "wipe_ng_plus_progress") => self.wipe_ng_plus_progress = boolean(value)?,
            ("rewards", "parts_per_mission") => r.parts_per_mission = number(value)?,
            ("rewards", "parts_per_chest") => r.parts_per_chest = number(value)?,
            ("rewards", "parts_per_loghunt_reward") => r.parts_per_loghunt_reward = number(value)?,
            ("rewards", "parts_per_arena_reward") => r.parts_per_arena_reward = number(value)?,
            ("rewards", "weapon_odds") => r.odds.weapon = number(value)?,
            ("rewards", "frame_odds") => r.odds.frame = number(value)?,
            ("rewards", "internal_odds") => r.odds.internal = number(value)?,
            ("rewards", "balance_slots") => r.odds.balance_slots = boolean(value)?,
            _ => return Err(format!("unknown setting [{section}] {key}")),
        }
        Ok(())
    }
}

fn boolean(v: &str) -> Result<bool, String> {
    match v.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Ok(true),
        "false" | "no" | "off" | "0" => Ok(false),
        _ => Err(format!("\"{v}\" is not true or false")),
    }
}

fn number(v: &str) -> Result<u32, String> {
    v.parse().map_err(|_| format!("\"{v}\" is not a whole number"))
}

fn pause_button(v: &str) -> Result<PauseButton, String> {
    match v.to_ascii_lowercase().as_str() {
        "nothing" => Ok(PauseButton::Nothing),
        "photo_mode" => Ok(PauseButton::PhotoMode),
        "pause_menu" => Ok(PauseButton::PauseMenu),
        _ => Err(format!("\"{v}\" is not nothing, photo_mode or pause_menu")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIPPED: &str = include_str!("../../../dist/ac6-roguelike.ini");

    #[test]
    fn shipped_ini_is_the_defaults() {
        let (cfg, warnings) = Config::parse(SHIPPED);
        assert_eq!(warnings, Vec::<String>::new());
        assert_eq!(cfg, Config::default());
    }

    #[cfg(feature = "diagnostics")]
    #[test]
    fn so_are_the_settings_for_developers() {
        let ini = format!("{SHIPPED}{}", include_str!("../../../dist/diagnostics.ini"));
        let (cfg, warnings) = Config::parse(&ini);
        assert_eq!(warnings, Vec::<String>::new());
        assert_eq!(cfg, Config::default());
        let (cfg, warnings) = Config::parse("[Diagnostics]\nHook_Grants = off ; comment\nsave_code=0");
        assert_eq!(warnings, Vec::<String>::new());
        assert!(!cfg.diagnostics.hook_grants && !cfg.diagnostics.save_code && cfg.diagnostics.save_scripts);
    }

    #[test]
    fn reads_values_and_reports_bad_lines() {
        let (cfg, warnings) = Config::parse(
            "\u{feff}[Gameplay]\r\nwipe_ng_plus_progress=Yes\nnope\n[Debug]\r\nLock_Menus = off ; comment\r\nkeys=1\nlog=No\nunlock_arena=on\n[other]\na=1",
        );
        assert!(!cfg.log && !cfg.lock_menus && cfg.wipe_ng_plus_progress);
        assert!(cfg.debug_keys && cfg.unlock_arena);
        assert_eq!(warnings.len(), 2);
    }

    #[test]
    fn the_pause_button_has_three_uses() {
        let read = |value: &str| Config::parse(&format!("[gameplay]\npause_button = {value}"));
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
        let (cfg, warnings) = Config::parse(old);
        assert_eq!((cfg, warnings.len()), (Config::default(), 3));
    }

    #[test]
    fn rewards_take_any_whole_number() {
        let (cfg, warnings) = Config::parse(
            "[rewards]\nparts_per_mission = 5000\nparts_per_chest=0\nparts_per_loghunt_reward=20\nparts_per_arena_reward=7\nweapon_odds = 0\nframe_odds = 700\nbalance_slots = false",
        );
        assert_eq!(warnings, Vec::<String>::new());
        assert_eq!(cfg.rewards.parts_per_mission, 5000);
        assert_eq!(cfg.rewards.parts_per_chest, 0);
        assert_eq!(cfg.rewards.parts_per_loghunt_reward, 20);
        assert_eq!(cfg.rewards.parts_per_arena_reward, 7);
        let odds = Odds {
            weapon: 0,
            frame: 700,
            internal: 25,
            balance_slots: false,
        };
        assert_eq!(cfg.rewards.odds, odds);
    }

    #[test]
    fn senseless_rewards_become_the_defaults() {
        let (cfg, warnings) = Config::parse("[rewards]\nparts_per_mission = -1\nweapon_odds = many");
        assert_eq!((cfg.rewards, warnings.len()), (Rewards::default(), 2));
        let (cfg, warnings) = Config::parse("[rewards]\nweapon_odds=0\nframe_odds=0\ninternal_odds=0");
        assert_eq!((cfg.rewards, warnings.len()), (Rewards::default(), 1));
    }
}
