//! The rules: when the player gets parts, and when they lose them.

use crate::death::Deaths;
use crate::debug::{self, WeakEnemies, Winner};
use crate::diagnostics::Recorder;
use crate::dismiss::Dismisser;
use crate::game::{self, Game, current_mission};
use crate::log;
use crate::rewards::{Giver, SharedLedger};
use crate::setup::{self, Setup};
use crate::start::{self, Reset};
use crate::wipe::Wipe;
use ac6rl_core::config::Config;
use ac6rl_core::flags::Snapshot;
use ac6rl_core::garage::Garage;
use ac6rl_core::ledger::{Due, Ledger};
use ac6rl_core::loghunt::Sources;
use ac6rl_core::menus;
use ac6rl_core::mission::{self, FIRST_MISSION, Place};
use ac6rl_core::params::Tables;
use ac6rl_core::reset::Endings;
use ac6rl_core::start::{has_frame, is_kit};
use ac6rl_core::sync::lock;
use ac6rl_game::game_thread;
use ac6rl_game::hook;
use ac6rl_game::locate::{EQUIP, REMOVE_ITEM};
use ac6rl_game::module::GameModule;
use ac6rl_game::popup;
use ac6rl_game::process::Process;
use ac6rl_game::records::Records;
use ac6rl_game::replay;
use ac6rl_game::start::Functions as StartFunctions;
use ac6rl_game::window::Hotkey;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_F1, VK_F2, VK_F3, VK_F4, VK_F9};

/// Something to do from time to time, or when a key is pressed.
type Step = fn(&mut Rules);

pub fn run(config: &Config) {
    const INPUT_INTERVAL: Duration = Duration::from_millis(30);
    const POLL_INTERVAL: Duration = Duration::from_millis(250);
    let mut recorder = Recorder::new(config);
    let Some(setup) = setup::run(config, &mut recorder) else {
        return;
    };
    let garage_menu_opened = Arc::clone(&setup.garage_menu_opened);
    let mut rules = Rules::new(config, setup, recorder);
    let mut keys: Vec<(Hotkey, Step)> = Vec::new();
    log!("--- ready");
    if config.debug_keys {
        keys.extend([
            (Hotkey::new(VK_F1), Rules::award_part as Step),
            (Hotkey::new(VK_F2), Rules::win_mission),
            (Hotkey::new(VK_F3), Rules::toggle_weak_enemies),
            (Hotkey::new(VK_F4), Rules::reset_parts),
            (Hotkey::new(VK_F9), Rules::add_marker),
        ]);
        log!(
            "--- testing keys: F1 awards a part, F2 wins the mission, F3 toggles weak enemies, F4 resets the parts, \
             F9 adds a numbered marker to this log"
        );
    }
    let mut dismisser = Dismisser::default();
    let mut next_poll = Instant::now();
    // A panic is already logged by the panic hook; go on.
    let mut run = |step: Step| drop(catch_unwind(AssertUnwindSafe(|| step(&mut rules))));
    loop {
        std::thread::sleep(INPUT_INTERVAL);
        dismisser.step();
        run(Rules::poll_restart);
        if garage_menu_opened.swap(false, Relaxed) {
            run(Rules::enter_garage);
        }
        if Instant::now() >= next_poll {
            let started = Instant::now();
            run(Rules::poll);
            // Never spend more than a fifth of the time reading.
            next_poll = Instant::now() + POLL_INTERVAL.max(started.elapsed() * 4);
        }
        for (key, action) in &mut keys {
            if key.pressed() {
                run(*action);
            }
        }
    }
}

/// Reports changes that the game has undone, and makes them again.
fn check_hooks(module: &GameModule, when: &str) {
    for address in hook::repair() {
        log!(
            "HOOK at +{:#x} was undone by the game, seen {when}, installed again",
            module.rva(address)
        );
    }
}

struct Rules {
    game: Game,
    recorder: Recorder,
    giver: Option<Giver>,
    ledger: SharedLedger,
    deaths: Arc<Deaths>,
    unlock_all: bool,
    /// What a full wipe clears, if a death is to be one.
    records: Option<Records>,
    flags: Option<Snapshot>,
    mission: Option<i32>,
    /// Whether what depends on the game's tables was done once.
    tables_read: bool,
    garage: Garage,
    endings: Endings,
    reset: Reset,
    weak: WeakEnemies,
    winner: Winner,
    markers: u32,
}

impl Rules {
    fn new(config: &Config, setup: Setup, recorder: Recorder) -> Self {
        let Setup {
            game,
            giver,
            ledger,
            deaths,
            records,
            ..
        } = setup;
        let functions = game.function(EQUIP).ok().zip(game.function(REMOVE_ITEM).ok());
        let functions = functions.map(|(equip, remove)| StartFunctions { equip, remove });
        Self {
            game,
            recorder,
            giver,
            ledger,
            deaths,
            unlock_all: config.unlock_all,
            records,
            flags: None,
            mission: None,
            tables_read: false,
            garage: Garage::default(),
            endings: Endings::default(),
            reset: Reset::new(functions),
            weak: WeakEnemies::default(),
            winner: Winner::default(),
            markers: 0,
        }
    }

    fn ledger(&self) -> MutexGuard<'_, Ledger> {
        lock(&self.ledger)
    }

    fn poll(&mut self) {
        let flags = self.game.flags();
        self.recorder.poll(&self.game, flags.as_ref());
        if let Some(flags) = flags {
            self.follow_flags(flags);
        }
        if self.game.at_title() && !self.deaths.running() {
            // What another save gave does not matter any more.
            self.ledger().forget_save();
            self.reset.forget_save();
        }
        self.poll_wins();
        self.poll_ending();
        self.poll_garage();
        self.poll_mission();
        if !self.tables_read {
            self.tables_read = self.read_tables().is_some();
        }
    }

    fn follow_flags(&mut self, now: Snapshot) {
        if let Some(event_flags) = self.game.event_flags() {
            self.winner.step(event_flags, &now);
        }
        if mission::results(&now) && !self.flags.as_ref().is_some_and(mission::results) {
            self.ledger().results_shown();
        }
        if let Some(old) = &self.flags {
            let due = self.ledger().without_results(old, &now);
            match due {
                Due::Owed(rewards) => {
                    for reward in rewards {
                        log!("LOGHUNT: the reward for {reward} came without a results screen");
                    }
                }
                Due::Ignored(rewards) if rewards.is_empty() => {}
                Due::Ignored(rewards) => log!(
                    "WIPE: {} reward(s) came back with their flags, they are not given",
                    rewards.len()
                ),
            }
        }
        self.flags = Some(now);
    }

    /// Once the game has loaded its tables.
    fn read_tables(&mut self) -> Option<()> {
        let tables = game::tables()?;
        match Sources::conditions(&Process, &tables) {
            Some(conditions) => self.ledger().set_sources(Sources::new(&conditions)),
            None => log!("ERROR: the conditions for Loghunt and arena rewards were not found, they may come twice"),
        }
        self.change_menus(&tables);
        Some(())
    }

    /// Notes when a mission is won that earns a part.
    fn poll_wins(&mut self) {
        let Some((row, flags)) = current_mission().zip(self.flags.as_ref()) else {
            return;
        };
        let Some(missions) = self.ledger().follow_wins(row, flags) else {
            return;
        };
        log!("REWARD: mission {row} won, rewards to give: {missions}");
    }

    /// Has the parts reset in the garage once the next playthrough has begun.
    fn poll_ending(&mut self) {
        let Some((row, playthrough)) = current_mission().zip(self.game.playthrough()) else {
            return;
        };
        let won = self.flags.as_ref().is_some_and(mission::won);
        let Some(new) = self.endings.update(row, playthrough, won, Instant::now()) else {
            return;
        };
        log!("RESET: an ending was reached, playthrough {} begins", new + 1);
        self.reset_soon();
    }

    /// Has the parts reset on the next visit to the garage. The last mission's own rewards would not survive it.
    fn reset_soon(&self) {
        self.ledger().drop_pending();
        self.reset.request();
        log!("RESET: the parts go back to the starter kit in the garage");
    }

    /// Follows the story's new start, and puts back the count of playthroughs. Runs often.
    fn poll_restart(&mut self) {
        self.recorder.follow(&self.game, self.deaths.running());
        if !self.deaths.running() {
            return;
        }
        let Some((row, count)) = current_mission().zip(self.game.playthrough()) else {
            return;
        };
        let Some(old) = self.deaths.update(row, count) else {
            return;
        };
        // Everything it takes is there, or the wipe does not begin.
        let wipe = self.records.and_then(|records| {
            Wipe::prepare(&self.game, records)
                .map_err(|e| log!("ERROR: this is no full wipe, only the parts are reset, {e}"))
                .ok()
        });
        let new = if wipe.is_some() { 0 } else { old };
        if self.game.player_data().is_some_and(|p| p.set_playthrough(new)) {
            log!("DEATH: the story has begun again, playthrough count {old} -> {count} -> {new}");
            if let Some(wipe) = wipe {
                wipe.apply();
                self.ledger().wiped();
            }
        } else {
            log!("ERROR: the playthrough count stays at {count}, and only the parts are reset");
        }
        self.garage.restarted();
        self.reset_soon();
    }

    fn poll_mission(&mut self) {
        let Some(now) = current_mission().filter(|now| self.mission != Some(*now)) else {
            return;
        };
        self.mission = Some(now);
        if Place::of(now) != Place::Garage {
            self.ledger().left_garage();
        }
        check_hooks(&self.game.module, &format!("when row {now} began"));
        if now == FIRST_MISSION {
            self.check_start();
        }
    }

    /// Tells whether the first mission is played with the right AC.
    fn check_start(&self) {
        match self.game.inventory().map(|i| has_frame(&i)) {
            Some(true) => log!("START: the player has the JAILBREAK frame"),
            Some(false) => log!("ERROR: the first mission began without the JAILBREAK frame"),
            None => log!("START: the inventory cannot be read yet"),
        }
    }

    /// Locks the menus that the player must not have, and opens others if the settings say so. The game keeps its tables
    /// until it ends, so once is enough.
    fn change_menus(&self, tables: &Tables) {
        let changes = menus::locks(&Process, tables, !self.unlock_all);
        match changes.and_then(|changes| start::apply("MENUS", &changes)) {
            Ok(changed) => log!("MENUS: the shop and training are locked, {changed} rows changed"),
            Err(e) => log!("ERROR: the menus are not locked, {e}"),
        }
        if !self.unlock_all {
            return;
        }
        let changes = menus::opens_arena(&Process, tables);
        match changes.and_then(|changes| start::apply("MENUS", &changes)) {
            Ok(changed) => log!("MENUS: OS Tuning and the whole arena are open, {changed} rows changed"),
            Err(e) => log!("ERROR: OS Tuning and the arena open as usual, {e}"),
        }
        match menus::story_missions(&Process, tables) {
            Ok(missions) => {
                log!("MENUS: {} missions can be replayed", missions.len());
                replay::show(missions);
            }
            Err(e) => log!("ERROR: only missions that were cleared can be replayed, {e}"),
        }
    }

    /// The garage's menu has just opened.
    fn enter_garage(&mut self) {
        self.garage.menu_opened(Instant::now());
        popup::allow(true);
        // If the player should have got here by a new start and did not, one from here may still work.
        if self.deaths.running() {
            self.deaths.retry_soon();
        }
        self.recorder.arrived(&self.game);
        self.give_reward();
        check_hooks(&self.game.module, "in the garage");
    }

    /// Lets popups open while the player is in the garage.
    fn poll_garage(&mut self) {
        let now = Instant::now();
        let here = self.flags.as_ref().is_some_and(Snapshot::in_garage);
        if self.garage.update(here, now) {
            check_hooks(&self.game.module, "in the garage");
        }
        let open = self.garage.is_open(now);
        popup::allow(open);
        if open {
            self.give_reward();
        }
        let waiting = popup::waiting();
        if self.garage.newly_overdue(waiting > 0, now) {
            let frames = game_thread::frames();
            log!("popup: {waiting} waiting for an open window, {frames} window frames so far");
        }
    }

    /// Resets the parts if that is due, and then hands out what the player has earned.
    fn give_reward(&mut self) {
        // Everything waits until the story has begun anew. Parts are only given on the game's thread.
        if self.deaths.running() || !game_thread::is_available() {
            return;
        }
        let Some(giver) = &self.giver else {
            return;
        };
        if current_mission().map(Place::of) == Some(Place::Garage) && self.has_start() {
            self.reset.first_visit();
        }
        if self.reset.step(giver, game_thread::run) {
            return;
        }
        let unshown = self.ledger().take_unshown();
        for part in unshown {
            log!("CHEST: the results screen did not show {part}");
            popup::announce(part);
        }
        if giver.owes() {
            let giver = giver.clone();
            game_thread::run(Box::new(move || giver.settle()));
        }
    }

    /// Whether the player has what a new game starts with and nothing else. Nothing changes that before the first visit
    /// to the garage, where the weapons are swapped.
    fn has_start(&self) -> bool {
        self.game.is_first_playthrough() && self.game.inventory().is_some_and(|i| is_kit(&i))
    }

    /// F1.
    fn award_part(&mut self) {
        // With another part, the weapons would stay.
        if self.has_start() {
            log!("F1: ignored, only works once the garage has swapped the starting weapons");
            return;
        }
        debug::award_part(&self.game, self.giver.as_ref());
    }

    fn win_mission(&mut self) {
        self.winner.win(&self.game);
    }

    fn toggle_weak_enemies(&mut self) {
        self.weak.press(&self.game);
    }

    /// F4.
    fn reset_parts(&mut self) {
        if !self.flags.as_ref().is_some_and(Snapshot::in_garage) {
            log!("F4: ignored, only works in the garage");
        } else {
            self.reset.request();
            log!("F4: the parts go back to the starter kit");
        }
    }

    /// F9.
    fn add_marker(&mut self) {
        self.poll();
        self.markers += 1;
        log!(
            "===== MARKER {} ===== mission row {:?}, playthrough count {:?}",
            self.markers,
            current_mission(),
            self.game.playthrough()
        );
        self.recorder.marker(&self.game);
    }
}
