//! The rules: when the player gets parts, and when they lose them.

use crate::award::random;
use crate::debug::{self, WeakEnemies, Winner};
use crate::diagnostics::Recorder;
use crate::dismiss::Dismisser;
use crate::game::{Game, PLAYTHROUGH, in_garage};
use crate::rewards::{self, ledger};
use crate::start::{self, Reset};
use crate::wipe::Wipe;
use crate::{death, log, setup};
use ac6rl_core::config::{Config, Rewards};
use ac6rl_core::flags::Snapshot;
use ac6rl_core::garage::Garage;
use ac6rl_core::inventory::Inventory;
use ac6rl_core::ledger::Due;
use ac6rl_core::loghunt::Sources;
use ac6rl_core::menus;
use ac6rl_core::mission;
use ac6rl_core::params::Tables;
use ac6rl_core::pool;
use ac6rl_core::reset::{Endings, GARAGE};
use ac6rl_core::start::{FIRST_MISSION, first_visit, has_frame, is_cleared, is_kit};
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
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_F1, VK_F2, VK_F3, VK_F4, VK_F9};

/// Something to do from time to time, or when a key is pressed.
type Step = fn(&mut Rules);

pub fn run(config: &Config) {
    const INPUT_INTERVAL: Duration = Duration::from_millis(30);
    const POLL_INTERVAL: Duration = Duration::from_millis(250);
    let mut recorder = Recorder::new(config);
    let Some((game, records)) = setup::run(config, &mut recorder) else {
        return;
    };
    let mut rules = Rules::new(config, game, records, recorder);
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
        if setup::garage_menu_opened() {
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
    rewards: Rewards,
    lock_menus: bool,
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
    fn new(config: &Config, game: Game, records: Option<Records>, recorder: Recorder) -> Self {
        /// Where these are on 1.09.1, in case other functions look the same.
        const EQUIP_AT: u64 = 0x46_E9F0;
        const REMOVE_ITEM_AT: u64 = 0x47_5150;
        let functions = game.known(EQUIP, EQUIP_AT).zip(game.known(REMOVE_ITEM, REMOVE_ITEM_AT));
        let functions = functions.map(|(equip, remove)| StartFunctions { equip, remove });
        Self {
            game,
            recorder,
            rewards: config.rewards,
            lock_menus: config.lock_menus,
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

    fn poll(&mut self) {
        self.game.refresh();
        let flags = self.game.flags();
        self.recorder.poll(&self.game, flags.as_ref());
        if let Some(flags) = flags {
            self.follow_flags(flags);
        }
        if self.game.at_title() {
            // What another save gave does not matter any more.
            ledger().forget_save();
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
        if let Some(manager) = self.game.event_flag_man() {
            let machines = self.game.instance(&["EsdRepository"], None);
            self.winner.step(manager, &now, machines);
        }
        if mission::results(&now) && !self.flags.as_ref().is_some_and(mission::results) {
            ledger().results_shown();
        }
        if let Some(old) = &self.flags {
            let due = ledger().without_results(old, &now);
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
            if self.game.is_first_playthrough() && first_visit(old, &now) {
                self.reset.first_visit();
            }
        }
        self.flags = Some(now);
    }

    /// Once the game has loaded its tables.
    fn read_tables(&mut self) -> Option<()> {
        let tables = self.game.tables()?;
        match Sources::conditions(&Process, &tables) {
            Some(conditions) => rewards::set_sources(Sources::new(&conditions)),
            None => log!("ERROR: the conditions for Loghunt and arena rewards were not found, they may come twice"),
        }
        self.change_menus();
        Some(())
    }

    /// Notes when a mission is won that earns a part.
    fn poll_wins(&mut self) {
        let Some((row, flags)) = self.game.current_mission().zip(self.flags.as_ref()) else {
            return;
        };
        let Some(missions) = ledger().follow_wins(row, flags) else {
            return;
        };
        log!(
            "REWARD: mission {row} won, rewards to give: {missions} of {} part(s)",
            self.rewards.parts_per_mission
        );
        // Not when it is played again.
        if row == FIRST_MISSION && self.game.is_first_playthrough() && !is_cleared(flags) {
            self.reset.first_visit();
        }
    }

    /// Has the parts reset in the garage once the next playthrough has begun.
    fn poll_ending(&mut self) {
        let Some((row, playthrough)) = self.game.current_mission().zip(self.game.playthrough()) else {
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
        ledger().drop_pending();
        self.reset.request();
        log!("RESET: the parts go back to the starter kit in the garage");
    }

    /// Follows the story's new start, and puts back the count of playthroughs. Runs often.
    fn poll_restart(&mut self) {
        self.recorder.follow(&self.game);
        if !death::running() {
            return;
        }
        let Some(((row, count), game_data)) = self
            .game
            .current_mission()
            .zip(self.game.playthrough())
            .zip(self.game.game_data_man())
        else {
            return;
        };
        let Some(old) = death::update(row, count) else {
            return;
        };
        // Everything it takes is there, or the wipe does not begin.
        let wipe = self.records.and_then(|records| {
            Wipe::prepare(&self.game, records)
                .map_err(|e| log!("ERROR: this is no full wipe, only the parts are reset, {e}"))
                .ok()
        });
        let new = if wipe.is_some() { 0 } else { old };
        // SAFETY: the count that the game itself had there, or that of a new game.
        let written = unsafe { Process.write(game_data + PLAYTHROUGH, &new.to_le_bytes()) };
        if written {
            log!("DEATH: the story has begun again, playthrough count {old} -> {count} -> {new}");
            if let Some(wipe) = wipe {
                wipe.apply();
            }
        } else {
            log!("ERROR: the playthrough count stays at {count}, and only the parts are reset");
        }
        self.garage.restarted();
        self.reset_soon();
    }

    fn poll_mission(&mut self) {
        let Some(now) = self.game.current_mission().filter(|now| self.mission != Some(*now)) else {
            return;
        };
        self.mission = Some(now);
        if now != GARAGE {
            ledger().left_garage();
        }
        check_hooks(&self.game.module, &format!("when row {now} began"));
        // The tables are gone at the title screen.
        if now >= 0 {
            self.change_menus();
        }
        if now == FIRST_MISSION {
            self.check_start();
        }
    }

    /// Tells whether the first mission is played with the right AC.
    fn check_start(&self) {
        let inventory = self.game.game_data_man().and_then(|g| Inventory::read(&Process, g));
        match inventory.map(|i| has_frame(&i)) {
            Some(true) => log!("START: the player has the JAILBREAK frame"),
            Some(false) => log!("ERROR: the first mission began without the JAILBREAK frame"),
            None => log!("START: the inventory cannot be read yet"),
        }
    }

    /// Locks and unlocks menus, as the settings say.
    fn change_menus(&self) {
        let Some(tables) = self.game.tables() else { return };
        if self.lock_menus {
            self.keep_locked(&tables);
        }
        if self.unlock_all {
            let changes = menus::opens_arena(&Process, &tables);
            match changes.and_then(|changes| start::apply("MENUS", &changes)) {
                Ok(0) => {}
                Ok(changed) => log!("MENUS: OS Tuning and the whole arena are open, {changed} rows changed"),
                Err(e) => log!("ERROR: OS Tuning and the arena open as usual, {e}"),
            }
            match menus::story_missions(&Process, &tables) {
                Ok(missions) if replay::show(&missions) => log!("MENUS: {} missions can be replayed", missions.len()),
                Ok(_) => {}
                Err(e) => log!("ERROR: only missions that were cleared can be replayed, {e}"),
            }
        }
    }

    /// Keeps the menus locked that the player must not have.
    fn keep_locked(&self, tables: &Tables) {
        let locked = match self.unlock_all {
            true => "the shop and training",
            false => "the shop, training and mission replay",
        };
        let changes =
            menus::locks(&Process, tables, !self.unlock_all).and_then(|changes| start::apply("MENUS", &changes));
        match changes {
            Ok(0) => {}
            Ok(changed) => log!("MENUS: {locked} stay locked, {changed} rows changed"),
            Err(e) => log!("ERROR: the menus are not locked, {e}"),
        }
        let flags = self.flags.as_ref();
        if flags.is_some_and(|f| f.is_set(menus::NEVER)) {
            log!("ERROR: the locked menus are open, flag {} is on", menus::NEVER);
        }
    }

    /// The garage's menu has just opened.
    fn enter_garage(&mut self) {
        self.garage.menu_opened(Instant::now());
        popup::allow(true);
        // If the player should have got here by a new start and did not, one from here may still work.
        if death::running() {
            death::retry_soon();
        }
        self.recorder.arrived(&self.game);
        self.give_reward();
        check_hooks(&self.game.module, "in the garage");
    }

    /// Lets popups open while the player is in the garage.
    fn poll_garage(&mut self) {
        let now = Instant::now();
        let here = self.flags.as_ref().is_some_and(in_garage);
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
        if death::running() || !game_thread::is_available() {
            return;
        }
        let Some((award, data)) = self.game.award().zip(self.game.game_data_man()) else {
            return;
        };
        if self.missed_swap(data) {
            self.reset.first_visit();
        }
        if self.reset.step(award, data, game_thread::run) {
            return;
        }
        let unshown = ledger().take_unshown();
        for part in unshown {
            log!("CHEST: the results screen did not show {part}");
            popup::announce(part);
        }
        let needle = self.needle_due(data);
        if (ledger().is_empty() && !needle) || Inventory::read(&Process, data).is_none() {
            return;
        }
        // VE-60SNA takes the place of the first part.
        let gifts = ledger().take(&self.rewards, needle);
        let odds = self.rewards.odds;
        game_thread::run(Box::new(move || {
            if let Some(inventory) = Inventory::read(&Process, data).filter(|_| needle)
                && let Some(part) = pool::draw_needle(|p| inventory.items.contains_key(&p), random())
            {
                award.give_part("REWARD before the Ice Worm", part);
            }
            for (why, parts) in gifts {
                match Inventory::read(&Process, data) {
                    Some(inventory) => award.give_random(why, &inventory, &odds, parts),
                    None => log!("ERROR: a {why} was lost, the inventory cannot be read"),
                }
            }
        }));
    }

    /// Whether the player needs VE-60SNA for the next mission and has none. Reads the flags anew, as the garage may
    /// have turned one on just before its menu opened.
    fn needle_due(&self, data: u64) -> bool {
        pool::needle_due(|flag| self.game.flag_is_on(flag))
            && Inventory::read(&Process, data)
                .is_some_and(|i| pool::draw_needle(|p| i.items.contains_key(&p), 0).is_some())
    }

    /// Whether the weapons are still to be swapped after quitting between the first mission and the
    /// garage.
    fn missed_swap(&self, data: u64) -> bool {
        self.game.current_mission() == Some(GARAGE)
            && self.game.is_first_playthrough()
            && Inventory::read(&Process, data).is_some_and(|i| is_kit(&i))
    }

    fn award_part(&mut self) {
        debug::award_part(&self.game, &self.rewards.odds);
    }

    fn win_mission(&mut self) {
        self.winner.win(&self.game);
    }

    fn toggle_weak_enemies(&mut self) {
        self.weak.press(&self.game);
    }

    /// F4.
    fn reset_parts(&mut self) {
        if !self.flags.as_ref().is_some_and(in_garage) {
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
            self.game.current_mission(),
            self.game.playthrough()
        );
        self.recorder.marker(&self.game);
    }
}
