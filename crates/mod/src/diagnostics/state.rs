//! Logs what changes in the game's data: event flags, inventory, counters.

use crate::game::{Game, PlayerData};
use crate::{death, log};
use ac6rl_core::catalogue;
use ac6rl_core::flags::{self, Snapshot};
use ac6rl_core::inventory::Inventory;
use ac6rl_core::item::ItemId;
use ac6rl_core::loghunt::Sources;
use ac6rl_core::memory::Memory;
use ac6rl_core::params::{self, Unlock};
use ac6rl_core::reset::GARAGE;
use ac6rl_core::watch::{Muter, Verdict, ranges};
use ac6rl_core::wipe as wiped;
use ac6rl_game::process::Process;
use std::collections::BTreeMap;

/// Mute a value after this many changes.
const MUTE_AFTER: u32 = 20;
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

/// How much of `PlayerGameData` to compare before and after the story began anew.
const PLAYER_BYTES: usize = 0x1A00;

/// Where `MapItemMan` keeps the parts that the garage is to show.
const POPUPS: u64 = 0x80;
/// The list, its count, and nothing after it.
const POPUP_BYTES: usize = 0x58;

/// To tell what the player keeps when the story begins anew.
struct Before {
    flags: Snapshot,
    inventory: Inventory,
    player: Vec<u8>,
}

pub struct State {
    flags: Option<Snapshot>,
    flag_muter: Muter<u32>,
    inventory: Option<Inventory>,
    words: BTreeMap<&'static str, Vec<u8>>,
    word_muter: Muter<(&'static str, usize)>,
    flow: Vec<u8>,
    flow_muter: Muter<usize>,
    params_logged: bool,
    /// Whether the player's AC has no AP left.
    destroyed: bool,
    /// Whether the story is beginning anew, and what the player had before that.
    restarting: bool,
    before: Option<Before>,
}

impl State {
    pub fn new() -> Self {
        Self {
            flags: None,
            flag_muter: Muter::new(MUTE_AFTER),
            inventory: None,
            words: BTreeMap::new(),
            word_muter: Muter::new(MUTE_AFTER),
            flow: Vec::new(),
            flow_muter: Muter::new(MUTE_AFTER),
            params_logged: false,
            destroyed: false,
            restarting: false,
            before: None,
        }
    }

    pub fn poll(&mut self, game: &Game, flags: Option<&Snapshot>) {
        if let Some(flags) = flags {
            self.poll_flags(flags);
        }
        self.poll_health(game);
        self.poll_inventory(game);
        self.poll_words(game);
        if !self.params_logged {
            self.params_logged = log_params(game).is_some();
        }
    }

    /// Runs often.
    pub fn follow(&mut self, game: &Game) {
        self.poll_flow();
        let restarting = death::running();
        if restarting && !self.restarting {
            self.note_before(game);
        }
        self.restarting = restarting;
    }

    /// Logs everything, and no longer mutes anything.
    pub fn marker(&mut self) {
        self.unmute();
        self.log_all();
    }

    fn unmute(&mut self) {
        self.flag_muter.reset();
        self.word_muter.reset();
        self.flow_muter.reset();
    }

    fn note_before(&mut self, game: &Game) {
        // What changes now is of interest even if it did before.
        self.unmute();
        let flags = game.flags();
        let inventory = game.inventory();
        let player = player_game_data(game).and_then(|p| Process.bytes(p, PLAYER_BYTES));
        self.before = None;
        if let Some(((flags, inventory), player)) = flags.zip(inventory).zip(player) {
            self.before = Some(Before {
                flags,
                inventory,
                player,
            });
        }
    }

    /// Logs what the new start has changed, before the parts are reset.
    pub fn arrived(&mut self, game: &Game) {
        let Some(before) = self.before.take() else { return };
        let Some(after) = game.flags() else {
            return;
        };
        let pick = |changes: &[(u32, bool)], on| changes.iter().filter(|c| c.1 == on).map(|c| c.0).collect::<Vec<_>>();
        let changes = after.changes_since(&before.flags);
        log!("KEPT: flags now off: {}", ranges(&pick(&changes, false)));
        log!("KEPT: flags now on: {}", ranges(&pick(&changes, true)));
        for (flag, on) in changes {
            if let Some(label) = flags::label(flag) {
                log!("  {flag} {}  <{label}>", if on { "ON" } else { "off" });
            }
        }
        if let Some(now) = game.inventory() {
            let changes = now.changes_since(&before.inventory);
            log!("KEPT: {} items changed", changes.len());
            for (item, was, is) in changes {
                log!("  {item}: {was} -> {is}");
            }
        }
        if let Some(now) = player_game_data(game).and_then(|p| Process.bytes(p, PLAYER_BYTES)) {
            let (old, new) = (before.player.as_chunks::<4>().0, now.as_chunks::<4>().0);
            let changed: Vec<_> = (0..old.len()).filter(|i| old[*i] != new[*i]).collect();
            log!(
                "KEPT: {} of {} values of PlayerGameData changed",
                changed.len(),
                old.len()
            );
            for i in changed.into_iter().take(200) {
                let [old, new] = [old[i], new[i]].map(u32::from_le_bytes);
                log!("  PlayerGameData+{:#x}: {old} -> {new}", 4 * i);
            }
        }
    }

    fn poll_flags(&mut self, now: &Snapshot) {
        match &self.flags {
            None => log_flags(now),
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
        self.flags = Some(now.clone());
    }

    /// Logs changes of the object that decides what follows a mission.
    fn poll_flow(&mut self) {
        const SIZE: usize = 0x200;
        let Some(now) = death::flow().and_then(|f| Process.bytes(f, SIZE)) else {
            return;
        };
        let old = std::mem::replace(&mut self.flow, now);
        let words = old.as_chunks::<4>().0.iter().zip(self.flow.as_chunks::<4>().0);
        for (i, (old, new)) in words.enumerate().filter(|(_, (old, new))| old != new) {
            let last = match self.flow_muter.check(i) {
                Verdict::Skip => continue,
                Verdict::Log => "",
                Verdict::LogLast => " (muted from now on)",
            };
            let [old, new] = [old, new].map(|w| u32::from_le_bytes(*w));
            log!("FLOW +{:#x}: {old} -> {new}{last}", 4 * i);
        }
    }

    /// Logs when the player's AC is destroyed, which is one way to lose.
    fn poll_health(&mut self, game: &Game) {
        const AP: u64 = 0x10;
        let fighting = game.current_mission().is_some_and(|row| row > 0 && row != GARAGE);
        let ap = player_game_data(game).and_then(|p| Process.i32(p + AP));
        let destroyed = fighting && ap == Some(0);
        if destroyed != self.destroyed {
            log!("PLAYER: AP is 0: {destroyed}, mission row {:?}", game.current_mission());
            self.destroyed = destroyed;
        }
    }

    fn poll_inventory(&mut self, game: &Game) {
        let Some(now) = game.inventory() else {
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
    fn poll_words(&mut self, game: &Game) {
        let game_data = game.player_data().and_then(PlayerData::address);
        let mut regions = vec![("GameDataMan", game_data), ("PlayerGameData", player_game_data(game))];
        let popups = game.instance(&["MapItemMan"]).map(|m| m + POPUPS);
        regions.push(("PartsToShow", popups));
        regions.extend(STATE_SINGLETONS.map(|name| (name, game.instance(&[name]))));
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

    fn log_all(&self) {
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
}

/// Logs the rows the mod will rely on, once the game has loaded its tables.
fn log_params(game: &Game) -> Option<()> {
    let tables = game.tables()?;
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
    if let Some(conditions) = Sources::conditions(&Process, &tables) {
        for (part, u) in &conditions {
            log!("  reward {}: type {} ref {}", part_name(*part), u.kind, u.reference);
        }
        let sources = Sources::new(&conditions);
        for (reward, part) in sources.list() {
            log!("  {reward}: {}", part_name(part));
        }
    }
    match wiped::chests(&Process, &tables) {
        Some(chests) => log!("  {} flags of chests with parts: {}", chests.len(), ranges(&chests)),
        None => log!("ERROR: the flags of chests were not found"),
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

fn player_game_data(game: &Game) -> Option<u64> {
    Process.ptr(game.player_data()?.address()? + 8)
}

/// Number and name of a part of any kind.
fn part_name(row: u32) -> String {
    let id = |category| ItemId::from_lot(category, row);
    let name = [0, 1, 5, 6, 7].into_iter().find_map(|c| catalogue::name(id(c)));
    format!("{row} \"{}\"", name.unwrap_or("?"))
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
