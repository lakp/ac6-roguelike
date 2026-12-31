//! Records what the game does, without changing it.

use crate::log;
use ac6rl_core::config::Diagnostics;
use ac6rl_core::flags::{self, Snapshot};
use ac6rl_core::inventory::Inventory;
use ac6rl_core::item::ItemId;
use ac6rl_core::memory::Memory;
use ac6rl_core::params::{self, Tables, Unlock};
use ac6rl_core::watch::{Muter, Verdict, ranges};
use ac6rl_game::grants::{self, Grant};
use ac6rl_game::locate::{self, ADD_ITEM, EVENT_FLAG_MAN, Found, GAME_DATA_MAN};
use ac6rl_game::module::{GameModule, game_version};
use ac6rl_game::process::Process;
use ac6rl_game::window::{self, Hotkey};
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_F9;

const INPUT_INTERVAL: Duration = Duration::from_millis(30);
const SINGLETON_INTERVAL: Duration = Duration::from_secs(5);
/// More changes than this at once means a save was loaded or reset: summarise them.
const BULK_FLAGS: usize = 150;
const BULK_WORDS: usize = 48;
const WATCHED_BYTES: usize = 0x200;

pub fn run(cfg: &Diagnostics) {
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
    if cfg.hook_grants {
        hook_grants(&module, &found);
    }

    let mut watcher = Watcher::new(cfg, module, found);
    let mut marker = Hotkey::new(VK_F9);
    let mut marks = 0;
    let mut next_poll = Instant::now();
    log!("--- watching. Press F9 in game to add a numbered marker.");
    loop {
        std::thread::sleep(INPUT_INTERVAL);
        let marked = marker.pressed();
        if marked || Instant::now() >= next_poll {
            next_poll = Instant::now() + cfg.poll_interval;
            // A panic is already logged by the panic hook; keep watching.
            let _ = catch_unwind(AssertUnwindSafe(|| watcher.poll()));
        }
        if marked {
            marks += 1;
            log!("===== MARKER {marks} =====");
            let _ = catch_unwind(AssertUnwindSafe(|| watcher.log_state()));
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

fn hook_grants(module: &GameModule, found: &BTreeMap<&str, Found>) {
    let Some(target) = found
        .get(ADD_ITEM)
        .and_then(Found::unique)
        .filter(|t| module.is_code(*t))
    else {
        log!("grant hook: skipped, {ADD_ITEM} was not found with certainty");
        return;
    };
    let game = module.clone();
    let observer = move |g: Grant| {
        let item = g.item.map_or_else(|| "unreadable item".to_owned(), |i| i.to_string());
        let callers: Vec<_> = g
            .callers
            .iter()
            .filter(|c| game.contains(**c))
            .take(8)
            .map(|c| format!("+{:#x}", game.rva(*c)))
            .collect();
        log!("GRANT {item} x{} from {}", g.quantity, callers.join(" < "));
    };
    // SAFETY: the pattern identified exactly one call target, inside the game's code.
    match unsafe { grants::observe(target, observer) } {
        Ok(()) => log!("grant hook: installed"),
        Err(e) => log!("grant hook: failed, {e}"),
    }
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
}

impl Watcher {
    fn new(cfg: &Diagnostics, module: GameModule, found: BTreeMap<&'static str, Found>) -> Self {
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
        }
    }

    fn poll(&mut self) {
        self.poll_singletons();
        self.poll_flags();
        self.poll_inventory();
        self.poll_words();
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
        let Some(game_data) = self.game_data_man() else { return };
        let regions = [
            ("GameDataMan", Some(game_data)),
            ("PlayerGameData", Process.ptr(game_data + 8)),
        ];
        for (region, base) in regions {
            let Some(now) = base.and_then(|b| Process.bytes(b, WATCHED_BYTES)) else {
                continue;
            };
            let word = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
            if let Some(old) = self.words.get(region) {
                let changed: Vec<_> = (0..WATCHED_BYTES)
                    .step_by(4)
                    .filter(|&i| word(old, i) != word(&now, i))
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
        let repository = self.instance(&["CSRegulationManager", "SoloParamRepository"], None)?;
        let tables = Tables::read(&Process, repository)?;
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
        "inventory: {} entries, tail index {}, {} distinct items",
        inv.count,
        inv.tail_index,
        inv.items.len()
    );
    for (item, n) in &inv.items {
        log!("  {item} x{n}");
    }
}
