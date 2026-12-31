//! Records what the game does.

use crate::debug::{Award, WeakEnemies, Winner};
use crate::log;
use ac6rl_core::config::Config;
use ac6rl_core::flags::{self, Snapshot};
use ac6rl_core::graph;
use ac6rl_core::inventory::Inventory;
use ac6rl_core::item::ItemId;
use ac6rl_core::memory::Memory;
use ac6rl_core::params::{self, Tables, Unlock};
use ac6rl_core::watch::{Muter, Verdict, ranges};
use ac6rl_game::capture::Capture;
use ac6rl_game::grants::{self, Call, Layer};
use ac6rl_game::locate::{
    self, ADD_FROM_CHEST, ADD_ITEM, ANNOUNCE_ITEM, EVENT_FLAG_MAN, Found, GAME_DATA_MAN, NEW_ENTRY, NEW_GAME,
    PUSH_POPUP, RESET_PLAYER,
};
use ac6rl_game::module::{GameModule, game_version};
use ac6rl_game::process::Process;
use ac6rl_game::scripts;
use ac6rl_game::window::{self, Hotkey};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_F1, VK_F2, VK_F3, VK_F9};

const INPUT_INTERVAL: Duration = Duration::from_millis(30);
const SINGLETON_INTERVAL: Duration = Duration::from_secs(5);
/// More changes than this at once means a save was loaded or reset: summarise them.
const BULK_FLAGS: usize = 150;
const BULK_WORDS: usize = 48;
const WATCHED_BYTES: usize = 0x200;

/// Objects the game keeps mission and arena state in. Their layouts are unknown.
const STATE_SINGLETONS: [&str; 5] = [
    "CSMissionMan",
    "CSMissionFlagMan",
    "CSArenaManager",
    "CSEventState",
    "CSDlc",
];
/// Clocks, AP and energy, which change constantly.
const NOISE: [(&str, usize); 4] = [
    ("GameDataMan", 0x114),
    ("GameDataMan", 0x11C),
    ("PlayerGameData", 0x10),
    ("PlayerGameData", 0x3C),
];

/// From here on `CSMissionMan` holds pointers and reused memory.
const MISSION_MAN_BYTES: usize = 0x20;

/// The list, its count, and nothing after it.
const POPUP_BYTES: usize = 0x58;

/// Row of the current mission in `MissionParam`, or -1. The garage has one too.
const CURRENT_MISSION: u64 = 0x24;
/// Functions to save together with those they call, and how many levels of calls to follow:
/// what a reward's popup needs, and the game's own way back to a new game.
const CODE_WANTED: [(&str, u32); 4] = [(PUSH_POPUP, 1), (ADD_FROM_CHEST, 1), (RESET_PLAYER, 1), (NEW_GAME, 2)];
const GARAGE: i32 = 9001;
/// Time for a mission's scripts to load after it becomes the current one.
const SCRIPT_DELAY: Duration = Duration::from_secs(10);

pub fn run(config: &Config) {
    let cfg = &config.diagnostics;
    log!(
        "game executable version: {}",
        game_version().as_deref().unwrap_or("unknown")
    );
    let Some(module) = GameModule::current() else {
        log!("ERROR: could not read the game's executable header");
        return;
    };
    log!("module size {:#x}, {} code section(s)", module.size, module.code.len());

    let start = Instant::now();
    while !window::exists() && start.elapsed() < cfg.window_timeout {
        std::thread::sleep(Duration::from_millis(250));
    }
    std::thread::sleep(cfg.startup_delay);

    let started = Instant::now();
    let found = locate::scan(&module);
    log!("--- functions (scan took {} ms)", started.elapsed().as_millis());
    for (name, f) in &found {
        log_site(&module, name, f);
    }
    let mut code = CodeSaver::new(cfg.save_code);
    // Before the hooks, which overwrite the start of a function.
    for (name, depth) in CODE_WANTED {
        if let Some(address) = found.get(name).and_then(Found::unique) {
            code.save_tree(&module, name, address, depth);
        }
    }
    if cfg.hook_grants {
        hook_grants(&module, &found, code);
    }

    let mut watcher = Watcher::new(cfg, module, found);
    let mut award = Hotkey::new(VK_F1);
    let mut win = Hotkey::new(VK_F2);
    let mut weak = Hotkey::new(VK_F3);
    let mut marker = Hotkey::new(VK_F9);
    let mut marks = 0;
    let mut next_poll = Instant::now();
    log!("--- watching. Press F9 in game to add a numbered marker.");
    if config.debug_keys {
        log!("--- testing keys: F1 awards a part, F2 wins the mission, F3 toggles weak enemies");
    }
    loop {
        std::thread::sleep(INPUT_INTERVAL);
        let marked = marker.pressed();
        if marked || Instant::now() >= next_poll {
            let started = Instant::now();
            // A panic is already logged by the panic hook; keep watching.
            let _ = catch_unwind(AssertUnwindSafe(|| watcher.poll()));
            // Never spend more than a fifth of the time reading.
            next_poll = Instant::now() + cfg.poll_interval.max(started.elapsed() * 4);
        }
        // Read the keys every time, so that a press is not remembered for later.
        for (key, action) in [
            (&mut award, Watcher::award_part as fn(&mut Watcher)),
            (&mut win, Watcher::win_mission),
            (&mut weak, Watcher::toggle_weak_enemies),
        ] {
            if key.pressed() && config.debug_keys {
                let _ = catch_unwind(AssertUnwindSafe(|| action(&mut watcher)));
            }
        }
        if marked {
            marks += 1;
            log!("===== MARKER {marks} =====");
            let _ = catch_unwind(AssertUnwindSafe(|| watcher.log_state()));
            watcher.save_scripts("marker");
        }
    }
}

fn log_site(module: &GameModule, name: &str, f: &Found) {
    let targets: Vec<_> = f
        .targets
        .iter()
        .take(8)
        .map(|&t| {
            let bytes = Process.bytes(t, 8).unwrap_or_default();
            let hex: Vec<_> = bytes.iter().map(|b| format!("{b:02X}")).collect();
            format!("+{:#x} [{}]", module.rva(t), hex.join(" "))
        })
        .collect();
    let verdict = match f.targets.len() {
        0 => "NOT FOUND",
        1 => "ok",
        _ => "AMBIGUOUS",
    };
    log!("{name}: {verdict}, {} match(es): {}", f.matches, targets.join(", "));
}

/// Writes the machine code of functions to a file: one line for each, with its relative address
/// and its bytes.
struct CodeSaver {
    capture: Capture,
    file: Option<File>,
}

impl CodeSaver {
    fn new(enabled: bool) -> Self {
        Self {
            capture: Capture::default(),
            file: enabled.then(|| log::side_file("ac6-roguelike.code.txt").ok()).flatten(),
        }
    }

    /// Saves these functions and everything they call directly.
    fn save_callers(&mut self, game: &GameModule, callers: &[u64]) {
        let Some(file) = &mut self.file else { return };
        for caller in callers {
            for (start, bytes) in self.capture.tree(game, *caller, 1) {
                let _ = writeln!(file, "{:x} {}", game.rva(start), hex(&bytes));
            }
        }
    }

    fn save_tree(&mut self, game: &GameModule, name: &str, root: u64, depth: u32) {
        let Some(file) = &mut self.file else { return };
        let functions = self.capture.tree(game, root, depth);
        for (start, bytes) in &functions {
            let _ = writeln!(file, "{:x} {}", game.rva(*start), hex(bytes));
        }
        log!("code of {name}: {} functions saved", functions.len());
    }
}

fn hook_grants(module: &GameModule, found: &BTreeMap<&str, Found>, code: CodeSaver) {
    let code = Arc::new(Mutex::new(code));
    for (name, layer) in [
        (ADD_ITEM, Layer::AddItem),
        (ANNOUNCE_ITEM, Layer::AddItemAnnounced),
        (ADD_FROM_CHEST, Layer::AddFromChest),
        (NEW_ENTRY, Layer::NewEntry),
    ] {
        let target = found.get(name).and_then(Found::unique);
        let Some(target) = target.filter(|t| module.is_code(*t)) else {
            log!("{name} hook: skipped, the function was not found with certainty");
            continue;
        };
        let (game, code) = (module.clone(), Arc::clone(&code));
        let observer = move |call: Call| log_call(&game, &code, name, &call);
        // SAFETY: the pattern identified exactly one place, inside the game's code.
        match unsafe { grants::observe(layer, target, observer) } {
            Ok(()) => log!("{name} hook: installed"),
            Err(e) => log!("{name} hook: failed, {e}"),
        }
    }
}

/// Logs a call, and saves the code of the functions it came through.
fn log_call(game: &GameModule, code: &Mutex<CodeSaver>, name: &str, call: &Call) {
    let callers: Vec<_> = call
        .callers
        .iter()
        .copied()
        .filter(|c| game.contains(*c))
        .take(10)
        .collect();
    let trace: Vec<_> = callers.iter().map(|c| format!("+{:#x}", game.rva(*c))).collect();
    let item = call.item.map(|i| format!(" {i}")).unwrap_or_default();
    log!("CALL {name}{item} x{} from {}", call.quantity, trace.join(" < "));

    code.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .save_callers(game, &callers);
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let digit = |d: u8| char::from(DIGITS[usize::from(d)]);
    bytes.iter().flat_map(|b| [digit(b >> 4), digit(b & 15)]).collect()
}

/// Saves event scripts and state machines, each once per session.
#[derive(Debug, Default)]
struct ScriptSaver {
    file: Option<File>,
    /// Hashes, because copies of the scripts would be found by the next search.
    saved: BTreeSet<u64>,
}

impl ScriptSaver {
    /// Writes one line per new script: what prompted the search, address, and contents.
    fn run(&mut self, reason: &str) {
        if self.file.is_none() {
            self.file = log::side_file("ac6-roguelike.scripts.txt").ok();
        }
        let Some(file) = &mut self.file else {
            log!("scripts: could not create the file");
            return;
        };
        let start = Instant::now();
        let (mut seen, mut new) = (0, 0);
        let searched = scripts::search(|addr, bytes| {
            seen += 1;
            let mut hasher = DefaultHasher::new();
            bytes.hash(&mut hasher);
            if self.saved.insert(hasher.finish()) && writeln!(file, "{reason} {addr:x} {}", hex(&bytes)).is_ok() {
                new += 1;
            }
        });
        log!(
            "scripts at {reason}: {seen} found, {new} new, searched {} MB in {} ms",
            searched >> 20,
            start.elapsed().as_millis()
        );
    }
}

/// Writes the memory around the names of maps in the repository of state machines, or around the
/// repository itself if there are none. One line for each stretch: address and contents.
fn save_machines(module: &GameModule, repository: u64, mission: i32) {
    const SEARCHED: usize = 0x4000;
    const SAVED: usize = 0x2000;
    const SAVED_WITHOUT_NAMES: usize = 0x800;
    let start = Instant::now();
    let ignore = |p| module.contains(p);
    let near = graph::reachable(&Process, &[repository], SEARCHED, ignore);
    let (mut names, mut roots) = (BTreeSet::new(), BTreeSet::new());
    for (at, block) in &near {
        let found = graph::map_names(&block.bytes);
        if !found.is_empty() {
            roots.extend([*at, block.parent]);
            names.extend(found);
        }
    }
    let saved = if roots.is_empty() {
        graph::reachable(&Process, &[repository], SAVED_WITHOUT_NAMES, ignore)
    } else {
        graph::reachable(&Process, &roots.into_iter().collect::<Vec<_>>(), SAVED, ignore)
    };
    let names: Vec<_> = names.into_iter().take(20).collect();
    let written = log::side_file(&format!("ac6-roguelike.machines-{mission}.txt")).and_then(|mut file| {
        writeln!(file, "repository {repository:x}, maps {}", names.join(" "))?;
        let mut next = 0;
        for (at, block) in &saved {
            if *at != next {
                write!(file, "\n{at:x} ")?;
            }
            file.write_all(hex(&block.bytes).as_bytes())?;
            next = at + graph::BLOCK;
        }
        writeln!(file)
    });
    log!(
        "state machines at {mission}: {} blocks searched, maps [{}], {} blocks saved in {} ms{}",
        near.len(),
        names.join(" "),
        saved.len(),
        start.elapsed().as_millis(),
        if written.is_ok() {
            ""
        } else {
            ", but the file could not be written"
        }
    );
}

struct Watcher {
    module: GameModule,
    found: BTreeMap<&'static str, Found>,
    max_flag: u32,
    singletons: BTreeMap<String, u64>,
    next_singletons: Instant,
    flags: Option<Snapshot>,
    flag_muter: Muter<u32>,
    inventory: Option<Inventory>,
    words: BTreeMap<&'static str, Vec<u8>>,
    word_muter: Muter<(&'static str, usize)>,
    params_logged: bool,
    mission: Option<i32>,
    /// When to save the current mission's scripts, if that is still to be done.
    scripts_due: Option<Instant>,
    scripts: Option<Arc<Mutex<ScriptSaver>>>,
    weak: WeakEnemies,
    winner: Winner,
}

impl Watcher {
    fn new(cfg: &ac6rl_core::config::Diagnostics, module: GameModule, found: BTreeMap<&'static str, Found>) -> Self {
        Self {
            module,
            found,
            max_flag: cfg.max_flag,
            singletons: BTreeMap::new(),
            next_singletons: Instant::now(),
            flags: None,
            flag_muter: Muter::new(cfg.mute_after),
            inventory: None,
            words: BTreeMap::new(),
            word_muter: Muter::new(cfg.mute_after),
            params_logged: false,
            mission: None,
            scripts_due: None,
            scripts: cfg.save_scripts.then(Arc::default),
            weak: WeakEnemies::default(),
            winner: Winner::default(),
        }
    }

    fn poll(&mut self) {
        self.poll_singletons();
        self.poll_flags();
        self.poll_inventory();
        self.poll_words();
        self.poll_mission();
        if !self.params_logged {
            self.params_logged = self.log_params().is_some();
        }
    }

    /// The object behind a singleton, preferring the game's own name for it over a pattern.
    fn instance(&self, names: &[&str], site: Option<&str>) -> Option<u64> {
        let named = names.iter().find_map(|n| self.singletons.get(*n).copied());
        let slot = named.or_else(|| self.found.get(site?)?.targets.first().copied())?;
        Process.ptr(slot)
    }

    fn event_flag_man(&self) -> Option<u64> {
        self.instance(&["CSEventFlagMan"], Some(EVENT_FLAG_MAN))
    }

    fn game_data_man(&self) -> Option<u64> {
        self.instance(&["GameDataMan"], Some(GAME_DATA_MAN))
    }

    fn player_game_data(&self) -> Option<u64> {
        Process.ptr(self.game_data_man()? + 8)
    }

    /// Saves the scripts of each mission once it has had time to load.
    fn poll_mission(&mut self) {
        let manager = self.instance(&["CSEventState"], None);
        let Some(now) = manager.and_then(|m| Process.i32(m + CURRENT_MISSION)) else {
            return;
        };
        if self.mission != Some(now) {
            self.mission = Some(now);
            self.scripts_due = (now > 0).then(|| Instant::now() + SCRIPT_DELAY);
        }
        if self.scripts_due.take_if(|due| Instant::now() >= *due).is_some() {
            self.save_scripts(&now.to_string());
            if now != GARAGE {
                self.save_machines(now);
            }
        }
    }

    /// Searches on another thread, because it takes seconds. Does nothing if one is running.
    fn save_scripts(&self, reason: &str) {
        let Some(saver) = self.scripts.clone() else { return };
        let reason = reason.to_owned();
        std::thread::spawn(move || {
            if let Ok(mut saver) = saver.try_lock() {
                saver.run(&reason);
            }
        });
    }

    /// Saves what the game keeps about the state machine of the current map, whatever its form.
    fn save_machines(&self, mission: i32) {
        let (Some(saver), Some(root)) = (self.scripts.clone(), self.instance(&["EsdRepository"], None)) else {
            return;
        };
        let module = self.module.clone();
        std::thread::spawn(move || {
            // Wait for the script search, which shares the file system and memory bandwidth.
            let _turn = saver.lock().unwrap_or_else(PoisonError::into_inner);
            save_machines(&module, root, mission);
        });
    }

    fn award_part(&mut self) {
        let function = [ANNOUNCE_ITEM, ADD_ITEM]
            .iter()
            .find_map(|name| self.found.get(name).and_then(Found::unique))
            .filter(|f| self.module.is_code(*f));
        let flags = self
            .event_flag_man()
            .and_then(|m| Snapshot::read(&Process, m, self.max_flag));
        let inventory = self.game_data_man().and_then(|g| Inventory::read(&Process, g));
        let push = self.found.get(PUSH_POPUP).and_then(Found::unique);
        let popup = push
            .filter(|f| self.module.is_code(*f))
            .zip(self.instance(&["MapItemMan"], None));
        match (function, flags, inventory) {
            (Some(add_item), Some(flags), Some(inventory)) => Award { add_item, popup }.give(&flags, &inventory),
            _ => log!("F1: ignored, the game is not ready or its add-item function was not found"),
        }
    }

    fn win_mission(&mut self) {
        let flags = self
            .event_flag_man()
            .and_then(|m| Snapshot::read(&Process, m, self.max_flag));
        match flags {
            Some(flags) => self.winner.start(&flags),
            None => log!("F2: ignored, the game is not ready"),
        }
    }

    fn toggle_weak_enemies(&mut self) {
        let rows = self.tables().and_then(|t| t.rows(&Process, "NpcParam"));
        match rows {
            Some(rows) => self.weak.toggle(&rows),
            None => log!("F3: ignored, the enemy table is not loaded"),
        }
    }

    fn tables(&self) -> Option<Tables> {
        Tables::read(
            &Process,
            self.instance(&["CSRegulationManager", "SoloParamRepository"], None)?,
        )
    }

    fn poll_singletons(&mut self) {
        if Instant::now() < self.next_singletons {
            return;
        }
        self.next_singletons = Instant::now() + SINGLETON_INTERVAL;
        let now = locate::singletons();
        if now.len() == self.singletons.len() {
            return;
        }
        log!("--- singletons: {} known", now.len());
        for (name, slot) in now.iter().filter(|(n, _)| !self.singletons.contains_key(*n)) {
            log!("  {name} at +{:#x}", self.module.rva(*slot));
        }
        for (name, site) in [("CSEventFlagMan", EVENT_FLAG_MAN), ("GameDataMan", GAME_DATA_MAN)] {
            let pattern = self.found.get(site).map(|f| &f.targets[..]).unwrap_or_default();
            let agrees = now.get(name).map(|slot| pattern.contains(slot));
            log!("{name}: singleton and pattern agree: {agrees:?}");
        }
        self.singletons = now;
    }

    fn poll_flags(&mut self) {
        let Some(now) = self
            .event_flag_man()
            .and_then(|m| Snapshot::read(&Process, m, self.max_flag))
        else {
            return;
        };
        match &self.flags {
            None => log_flags(&now),
            Some(old) => {
                let changes = now.changes_since(old);
                if changes.len() > BULK_FLAGS {
                    let pick = |on| changes.iter().filter(|c| c.1 == on).map(|c| c.0).collect::<Vec<_>>();
                    log!("FLAGS {} changed at once (save loaded or reset?)", changes.len());
                    log!("  now on:  {}", ranges(&pick(true)));
                    log!("  now off: {}", ranges(&pick(false)));
                } else {
                    for (flag, on) in changes {
                        let last = match self.flag_muter.check(flag) {
                            Verdict::Skip => continue,
                            Verdict::Log => "",
                            Verdict::LogLast => " (muted from now on)",
                        };
                        let label = flags::label(flag).map(|l| format!("  <{l}>")).unwrap_or_default();
                        log!("FLAG {flag} {}{label}{last}", if on { "ON" } else { "off" });
                    }
                }
            }
        }
        self.winner.step(&now);
        self.flags = Some(now);
    }

    fn poll_inventory(&mut self) {
        let Some(now) = self.game_data_man().and_then(|g| Inventory::read(&Process, g)) else {
            return;
        };
        match &self.inventory {
            None => log_inventory(&now),
            Some(old) => {
                for (item, was, is) in now.changes_since(old) {
                    log!("INVENTORY {item}: {was} -> {is}");
                }
            }
        }
        self.inventory = Some(now);
    }

    /// Watches the start of the player's data to find counters such as the playthrough number.
    fn poll_words(&mut self) {
        let game_data = self.game_data_man();
        let mut regions = vec![("GameDataMan", game_data), ("PlayerGameData", self.player_game_data())];
        let popups = self.instance(&["MapItemMan"], None).map(|m| m + grants::POPUPS);
        regions.push(("PartsToShow", popups));
        regions.extend(STATE_SINGLETONS.map(|name| (name, self.instance(&[name], None))));
        for (region, base) in regions {
            let size = match region {
                "CSMissionMan" => MISSION_MAN_BYTES,
                "PartsToShow" => POPUP_BYTES,
                _ => WATCHED_BYTES,
            };
            let Some(now) = base.and_then(|b| Process.bytes(b, size)) else {
                continue;
            };
            let word = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
            if let Some(old) = self.words.get(region) {
                let changed: Vec<_> = (0..size)
                    .step_by(4)
                    .filter(|&i| word(old, i) != word(&now, i) && !NOISE.contains(&(region, i)))
                    .collect();
                if changed.len() > BULK_WORDS {
                    log!("DATA {region}: {} values changed at once", changed.len());
                } else {
                    for i in changed {
                        let last = match self.word_muter.check((region, i)) {
                            Verdict::Skip => continue,
                            Verdict::Log => "",
                            Verdict::LogLast => " (muted from now on)",
                        };
                        log!("DATA {region}+{i:#x}: {} -> {}{last}", word(old, i), word(&now, i));
                    }
                }
            }
            self.words.insert(region, now);
        }
    }

    fn log_state(&self) {
        match &self.flags {
            Some(f) => log_flags(f),
            None => log!("flags: not available yet"),
        }
        match &self.inventory {
            Some(i) => log_inventory(i),
            None => log!("inventory: not available yet"),
        }
        for (region, bytes) in &self.words {
            log!("{region}, non-zero values:");
            for (i, w) in bytes
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .filter(|(_, w)| **w != [0; 4])
            {
                log!("  +{:#x} = {}", i * 4, u32::from_le_bytes(*w));
            }
        }
    }

    /// Logs the rows the mod will rely on, once the game has loaded its tables.
    fn log_params(&self) -> Option<()> {
        let tables = self.tables()?;
        let rows = |name: &str| {
            let rows = tables.rows(&Process, name);
            if rows.is_none() {
                log!("  {name}: missing");
            }
            rows.unwrap_or_default()
        };
        log!("--- params: {} tables", tables.len());
        for name in ["UnlockParam_MenuCommand", "UnlockParam_DLC"] {
            for (id, at) in rows(name) {
                if let Some(u) = Unlock::read(&Process, at) {
                    log!("  {name} {id}: type {} ref {}", u.kind, u.reference);
                }
            }
        }
        for (id, at) in rows("CharaInitParam") {
            // Starter AC, and the row that lists the C3 frame.
            if id == 30_000_020 || id == 9988 {
                for (slot, offset, category) in params::LOADOUT {
                    let part = Process.i32(at + offset).filter(|v| *v > 0);
                    if let Some(p) = part {
                        log!(
                            "  CharaInitParam {id} {slot}: {}",
                            ItemId::from_lot(*category, p as u32)
                        );
                    }
                }
            }
        }
        for (id, at) in rows("ItemLotParam") {
            if let Some(part) = params::lot_part(&Process, at) {
                log!("  ItemLotParam {id}: {part}");
            }
        }
        Some(())
    }
}

fn log_flags(s: &Snapshot) {
    let on = s.set_flags();
    log!(
        "flags: {} groups of {}, {} on: {}",
        s.group_count(),
        s.flags_per_group(),
        on.len(),
        ranges(&on)
    );
    for flag in on {
        if let Some(l) = flags::label(flag) {
            log!("  {flag} on  <{l}>");
        }
    }
}

fn log_inventory(inv: &Inventory) {
    log!(
        "inventory: {} entries, slots {}, {} distinct items",
        inv.count,
        inv.slots,
        inv.items.len()
    );
    for (item, n) in &inv.items {
        log!("  {item} x{n}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_memory_around_map_names() {
        let dir = std::env::temp_dir();
        log::open(&dir);
        let name: Vec<u16> = "m01_02_60_00".encode_utf16().chain([0; 0x200]).collect();
        let machine = [0x5EED_5EEDu64, name.as_ptr() as u64];
        let repository = [machine.as_ptr() as u64];
        let module = GameModule::current().unwrap();
        save_machines(&module, repository.as_ptr() as u64, 1);
        let saved = std::fs::read_to_string(dir.join("ac6-roguelike.machines-1.txt")).unwrap();
        assert!(saved.lines().next().unwrap().ends_with("maps m01_02_60_00"));
        assert!(saved.contains("ed5eed5e00000000"));
    }
}
