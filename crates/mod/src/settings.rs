//! Reads `ac6-roguelike.ini`, and brings it up to date if it does not fit this version.

use ac6rl_core::config::{Config, Ini, decode};
use std::fs::{self, File};
use std::io::{ErrorKind, Result, Write};
use std::path::Path;

const INI: &str = "ac6-roguelike.ini";

/// Also returns what to log about it.
pub fn load(dir: &Path) -> (Config, Vec<String>) {
    let path = dir.join(INI);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            let warning = format!("WARNING: using default settings, could not read {INI}: {}", e.kind());
            return (Ini::read("").config, vec![warning]);
        }
    };
    let ini = Ini::read(&decode(&bytes));
    let changes = ini.changes.iter().map(|c| format!("WARNING: {INI}: {c}"));
    let mut messages: Vec<_> = changes.collect();
    if let Some(text) = &ini.repaired {
        messages.push(match replace(&path, text) {
            Ok(()) => format!("{INI} was brought up to date"),
            Err(e) => format!("ERROR: {INI} could not be brought up to date: {}", e.kind()),
        });
    }
    (ini.config, messages)
}

/// Replaces the file in one go, so that there always is a whole one.
fn replace(path: &Path, text: &str) -> Result<()> {
    let new = path.with_extension("ini.new");
    let write = |mut file: File| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    };
    let replaced = File::create(&new).and_then(write).and_then(|()| fs::rename(&new, path));
    if replaced.is_err() {
        let _ = fs::remove_file(&new);
    }
    replaced
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brings_the_file_up_to_date_once() {
        let dir = std::env::temp_dir().join(format!("ac6-roguelike-settings-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let up_to_date = |messages: &[String]| messages.last().is_some_and(|m| m.ends_with("was brought up to date"));

        let load_only = || {
            let written = || fs::metadata(dir.join(INI)).unwrap().modified().unwrap();
            let (before, loaded) = (written(), load(&dir));
            assert_eq!(written(), before, "the file is left alone");
            loaded
        };

        let (defaults, messages) = load(&dir);
        assert!(up_to_date(&messages), "there was no file: {messages:?}");
        assert_eq!(load_only(), (defaults, vec![]));

        fs::write(dir.join(INI), "[rewards]\nparts_per_chest = 3\nweapon_odds = 40").unwrap();
        let (config, messages) = load(&dir);
        assert_eq!(config.rewards.parts_per_chest, 3);
        assert!(up_to_date(&messages), "{messages:?}");
        assert_eq!(load_only(), (config, vec![]));

        let files: Vec<_> = fs::read_dir(&dir).unwrap().map(|f| f.unwrap().file_name()).collect();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(files, [INI]);
    }
}
