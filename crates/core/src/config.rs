//! `ac6-roguelike.ini`.

use crate::pool::Odds;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// Enables the testing keys F1 to F4.
    pub debug_keys: bool,
    /// Keeps the shop, training and mission replay locked.
    pub lock_menus: bool,
    /// Keeps the pause menu from opening during missions and arena fights.
    pub block_pause_menu: bool,
    /// A death also resets chests and the progress that outlasts the story.
    pub wipe_ng_plus_progress: bool,
    pub rewards: Rewards,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostics {
    /// Hook the game's add-item function to log where each grant comes from.
    pub hook_grants: bool,
    /// Save the machine code of functions that add items next to the log.
    pub save_code: bool,
    /// Save the scripts and state machines of each mission visited next to the log.
    pub save_scripts: bool,
    pub poll_interval: Duration,
    /// How long to wait after the game window appears before touching anything.
    pub startup_delay: Duration,
    /// Give up waiting for the game window after this long and carry on.
    pub window_timeout: Duration,
    /// Event flags at or above this ID are ignored.
    pub max_flag: u32,
    /// Stop logging a value after it has changed this many times.
    pub mute_after: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            debug_keys: true,
            lock_menus: true,
            block_pause_menu: true,
            wipe_ng_plus_progress: false,
            rewards: Rewards::default(),
            diagnostics: Diagnostics {
                hook_grants: true,
                save_code: true,
                save_scripts: true,
                poll_interval: Duration::from_millis(250),
                startup_delay: Duration::from_millis(5000),
                window_timeout: Duration::from_millis(120_000),
                max_flag: u32::MAX,
                mute_after: 20,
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
        let d = &mut self.diagnostics;
        let r = &mut self.rewards;
        match (section, key) {
            ("diagnostics", "hook_grants") => d.hook_grants = boolean(value)?,
            ("diagnostics", "save_code") => d.save_code = boolean(value)?,
            ("diagnostics", "save_scripts") => d.save_scripts = boolean(value)?,
            ("debug", "keys") => self.debug_keys = boolean(value)?,
            ("debug", "lock_menus") => self.lock_menus = boolean(value)?,
            ("gameplay", "block_pause_menu") => self.block_pause_menu = boolean(value)?,
            ("gameplay", "wipe_ng_plus_progress") => self.wipe_ng_plus_progress = boolean(value)?,
            ("rewards", "parts_per_mission") => r.parts_per_mission = number(value)?,
            ("rewards", "parts_per_chest") => r.parts_per_chest = number(value)?,
            ("rewards", "parts_per_loghunt_reward") => r.parts_per_loghunt_reward = number(value)?,
            ("rewards", "parts_per_arena_reward") => r.parts_per_arena_reward = number(value)?,
            ("rewards", "weapon_odds") => r.odds.weapon = number(value)?,
            ("rewards", "frame_odds") => r.odds.frame = number(value)?,
            ("rewards", "internal_odds") => r.odds.internal = number(value)?,
            ("rewards", "balance_slots") => r.odds.balance_slots = boolean(value)?,
            ("diagnostics", "poll_interval_ms") => d.poll_interval = millis(value, 50)?,
            ("diagnostics", "startup_delay_ms") => d.startup_delay = millis(value, 0)?,
            ("diagnostics", "window_timeout_ms") => d.window_timeout = millis(value, 0)?,
            ("diagnostics", "max_flag") => d.max_flag = number(value)?,
            ("diagnostics", "mute_after") => d.mute_after = number(value)?,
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

fn millis(v: &str, min: u32) -> Result<Duration, String> {
    Ok(Duration::from_millis(number(v)?.max(min).into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_ini_is_the_defaults() {
        let (cfg, warnings) = Config::parse(include_str!("../../../dist/ac6-roguelike.ini"));
        assert_eq!(warnings, Vec::<String>::new());
        assert_eq!(cfg, Config::default());
    }

    #[test]
    fn reads_values_and_reports_bad_lines() {
        let (cfg, warnings) = Config::parse(
            "\u{feff}[Diagnostics]\r\nHook_Grants = off ; comment\r\npoll_interval_ms=1\nmax_flag=x\nnope\n[debug]\nlock_menus=false\n[gameplay]\nblock_pause_menu=no\nwipe_ng_plus_progress = yes\n[other]\na=1",
        );
        assert!(cfg.wipe_ng_plus_progress);
        assert!(!cfg.diagnostics.hook_grants && !cfg.lock_menus && !cfg.block_pause_menu);
        assert_eq!(cfg.diagnostics.poll_interval, Duration::from_millis(50));
        assert_eq!(cfg.diagnostics.max_flag, Config::default().diagnostics.max_flag);
        assert_eq!(warnings.len(), 3);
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
