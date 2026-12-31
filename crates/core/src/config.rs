//! `ac6-roguelike.ini`.

use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// Enables the testing keys F1, F2 and F3.
    pub debug_keys: bool,
    pub diagnostics: Diagnostics,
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
        (cfg, warnings)
    }

    fn set(&mut self, section: &str, key: &str, value: &str) -> Result<(), String> {
        let d = &mut self.diagnostics;
        match (section, key) {
            ("diagnostics", "hook_grants") => d.hook_grants = boolean(value)?,
            ("diagnostics", "save_code") => d.save_code = boolean(value)?,
            ("diagnostics", "save_scripts") => d.save_scripts = boolean(value)?,
            ("debug", "keys") => self.debug_keys = boolean(value)?,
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
            "\u{feff}[Diagnostics]\r\nHook_Grants = off ; comment\r\npoll_interval_ms=1\nmax_flag=x\nnope\n[other]\na=1",
        );
        assert!(!cfg.diagnostics.hook_grants);
        assert_eq!(cfg.diagnostics.poll_interval, Duration::from_millis(50));
        assert_eq!(cfg.diagnostics.max_flag, Config::default().diagnostics.max_flag);
        assert_eq!(warnings.len(), 3);
    }
}
