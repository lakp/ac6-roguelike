//! The rules: when the player gets parts, and when they lose them.

use crate::award::random;
use crate::debug::{self, WeakEnemies, Winner};
use crate::diagnostics::Recorder;
use crate::dismiss::Dismisser;
use crate::game::{Game, PLAYTHROUGH, in_garage};
use crate::start::{self, Reset};
use crate::{death, log, rewards, setup, wipe};
use ac6rl_core::config::{Config, Rewards};
use ac6rl_core::flags::Snapshot;
use ac6rl_core::inventory::Inventory;
use ac6rl_core::loghunt::{Reward, Sources};
use ac6rl_core::menus;
use ac6rl_core::mission::{self, Earned};
use ac6rl_core::pool;
use ac6rl_core::reset::{Endings, GARAGE};
use ac6rl_core::start::{FIRST_MISSION, first_visit, has_frame, is_cleared, is_kit};
use ac6rl_core::wipe as wiped;
use ac6rl_game::hook;
use ac6rl_game::locate::{EQUIP, REMOVE_ITEM};
use ac6rl_game::module::GameModule;
use ac6rl_game::popup;
use ac6rl_game::process::Process;
use ac6rl_game::records::Records;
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
    wipe_progress: bool,
    records: Option<Records>,
    flags: Option<Snapshot>,
    mission: Option<i32>,
    /// Whether what depends on the game's tables was done once.
    tables_read: bool,
    /// Since when the player has been in the garage.
    garage: Option<Instant>,
    /// Whether the garage's menu has opened since then.
    garage_menu: bool,
    popup_overdue: bool,
    earned: Earned,
    /// Loghunt and arena rewards that no results screen showed.
    owed: Vec<Reward>,
    /// Whether a full wipe was done and no mission has begun since.
    wiped: bool,
    endings: Endings,
    /// Whether the parts are to be reset in the garage.
    reset_due: bool,
    /// Whether only the garage's menu shows that the player has arrived there.
    wait_for_menu: bool,
    weak: WeakEnemies,
    winner: Winner,
    markers: u32,
}

impl Rules {
    fn new(config: &Config, game: Game, records: Option<Records>, recorder: Recorder) -> Self {
        Self {
            game,
            recorder,
            rewards: config.rewards,
            lock_menus: config.lock_menus,
            wipe_progress: config.wipe_ng_plus_progress,
            records,
            flags: None,
            mission: None,
            tables_read: false,
            garage: None,
            garage_menu: false,
            popup_overdue: false,
            earned: Earned::default(),
            owed: Vec::new(),
            wiped: false,
            endings: Endings::default(),
            reset_due: false,
            wait_for_menu: false,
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
            rewards::take_unshown();
        }
        if let Some(old) = &self.flags {
            let owed = rewards::without_results(old, &now);
            // If the game still knows what was reached before a wipe, it turns these flags on again.
            match self.wiped && !owed.is_empty() {
                true => log!(
                    "WIPE: {} reward(s) came back with their flags, they are not given",
                    owed.len()
                ),
                false => self.owed.extend(owed),
            }
            if self.game.is_first_playthrough() && first_visit(old, &now) {
                start::first_visit();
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
        self.lock_menus();
        Some(())
    }

    /// Notes when a mission is won that earns a part.
    fn poll_wins(&mut self) {
        if self.game.at_title() {
            // What another save gave does not matter any more.
            rewards::forget_save();
            start::forget_save();
            self.reset_due = false;
            self.owed.clear();
        }
        let first = self.game.is_first_playthrough();
        if let Some((row, flags)) = self.game.current_mission().zip(self.flags.as_ref())
            && self.earned.update(row, flags)
        {
            log!(
                "REWARD: mission {row} won, rewards to give: {} of {} part(s)",
                self.earned.rewards,
                self.rewards.parts_per_mission
            );
            // Not when it is played again.
            if first && row == FIRST_MISSION && !is_cleared(flags) {
                start::first_visit();
            }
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
        log!(
            "RESET: an ending was reached, playthrough {} begins, the parts are to be reset",
            new + 1
        );
        self.reset_soon();
    }

    /// Has the parts reset on the next visit to the garage.
    fn reset_soon(&mut self) {
        // The last mission's own rewards would not survive it.
        self.earned.rewards = 0;
        self.owed.clear();
        rewards::take_unshown();
        self.reset_due = true;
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
        let new = if self.wipe_progress { 0 } else { old };
        // SAFETY: the count that the game itself had there, or that of a new game.
        let written = unsafe { Process.write(game_data + PLAYTHROUGH, &new.to_le_bytes()) };
        match written {
            true => log!("DEATH: the story has begun again, playthrough count {old} -> {count} -> {new}"),
            false => log!("ERROR: the playthrough count stays at {count}"),
        }
        if self.wipe_progress {
            self.wipe();
        }
        self.garage = None;
        self.garage_menu = false;
        self.wait_for_menu = true;
        self.reset_soon();
    }

    /// Resets what the story's new start has left. The garage's state machine has not begun yet.
    fn wipe(&mut self) {
        let Some(manager) = self.game.event_flag_man() else {
            log!("ERROR: chests and progress stay, the flags were not found");
            return;
        };
        match self.game.tables().and_then(|t| wiped::chests(&Process, &t)) {
            Some(chests) => wipe::turn_off(manager, "chests with parts", &chests),
            None => log!("ERROR: chests stay as they are, their table was not found"),
        }
        wipe::turn_off(manager, "arena, Loghunt and endings", &wiped::progress());
        if let Some((records, game_data)) = self.records.zip(self.game.game_data_man()) {
            let clear = move || {
                // SAFETY: this is the game's thread. The player has just arrived in the garage with their save.
                for line in unsafe { records.clear(game_data) } {
                    log!("WIPE: {line}");
                }
            };
            // The windows of the loading screen are open by now.
            if popup::on_game_thread(Box::new(clear)).is_err() {
                log!("ERROR: arena, Loghunt and OS Tuning stay, the game's thread cannot be used");
            }
        }
        // These can all be earned again.
        rewards::forget_save();
        self.wiped = true;
    }

    fn poll_mission(&mut self) {
        let Some(now) = self.game.current_mission().filter(|now| self.mission != Some(*now)) else {
            return;
        };
        self.mission = Some(now);
        self.wiped &= now == GARAGE;
        check_hooks(&self.game.module, &format!("when row {now} began"));
        // The tables are gone at the title screen.
        if now >= 0 {
            self.lock_menus();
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

    /// Keeps the menus locked that the player must not have, unless the settings say otherwise.
    fn lock_menus(&self) {
        let Some(tables) = self.game.tables().filter(|_| self.lock_menus) else {
            return;
        };
        let locked = menus::locks(&Process, &tables).and_then(|changes| start::apply("MENUS", &changes));
        match locked {
            Ok(0) => {}
            Ok(changed) => log!("MENUS: the shop, training and mission replay are locked, {changed} rows changed"),
            Err(e) => log!("ERROR: the menus are not locked, {e}"),
        }
        let flags = self.flags.as_ref();
        if flags.is_some_and(|f| f.is_set(menus::NEVER)) {
            log!("ERROR: the locked menus are open, flag {} is on", menus::NEVER);
        }
    }

    /// The garage's menu has just opened.
    fn enter_garage(&mut self) {
        self.garage = Some(Instant::now());
        self.garage_menu = true;
        self.wait_for_menu = false;
        popup::allow(true);
        // If the player should have got here by a new start and did not, one from here may still work.
        let retry = || {
            death::retry();
        };
        if death::running() && popup::on_game_thread(Box::new(retry)).is_err() {
            log!("ERROR: the story stays, the game's thread cannot be used");
        }
        self.recorder.arrived(&self.game);
        self.give_reward();
        check_hooks(&self.game.module, "in the garage");
    }

    /// Lets popups open while the player is in the garage.
    fn poll_garage(&mut self) {
        /// The flag for the garage can come on this long after its menu opens.
        const LAG: Duration = Duration::from_secs(2);
        /// If the menu was not recognised, wait this long for it.
        const SETTLE: Duration = Duration::from_secs(3);
        const OVERDUE: Duration = Duration::from_secs(10);
        let stay = |garage: Option<Instant>| garage.map(|since| since.elapsed()).unwrap_or_default();
        let here = self.flags.as_ref().is_some_and(in_garage);
        if here && self.garage.is_none() {
            self.garage = Some(Instant::now());
            check_hooks(&self.game.module, "in the garage");
        } else if !here && !(self.garage_menu && stay(self.garage) < LAG) {
            self.garage = None;
            self.garage_menu = false;
        }
        let stay = stay(self.garage);
        let ready = self.garage_menu || (stay > SETTLE && !self.wait_for_menu);
        popup::allow(ready);
        if ready {
            self.give_reward();
        }
        let (waiting, frames) = popup::waiting();
        let overdue = waiting > 0 && stay > OVERDUE;
        if overdue && !self.popup_overdue {
            log!("popup: {waiting} waiting for an open window, {frames} window frames so far");
        }
        self.popup_overdue = overdue;
    }

    /// Hands out the parts for a mission won, if there is one to reward.
    fn give_reward(&mut self) {
        // Everything else waits until the story has begun anew.
        if death::running() || self.run_reset() {
            return;
        }
        for part in rewards::take_unshown() {
            log!("CHEST: the results screen did not show {part}");
            popup::announce(part);
        }
        let Some((award, data)) = self.game.award().zip(self.game.game_data_man()) else {
            return;
        };
        let needle = self.needle_due(data);
        if (self.earned.rewards == 0 && self.owed.is_empty() && !needle) || Inventory::read(&Process, data).is_none() {
            return;
        }
        let mut gifts = rewards::parts_for(&self.rewards, &std::mem::take(&mut self.owed));
        if self.earned.rewards > 0 {
            self.earned.rewards -= 1;
            // VE-60SNA takes the place of the first part.
            let parts = self.rewards.parts_per_mission;
            gifts.push(("REWARD", parts.saturating_sub(u32::from(needle))));
        }
        let odds = self.rewards.odds;
        let give = move || {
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
        };
        if let Err(give) = popup::on_game_thread(Box::new(give)) {
            give();
        }
    }

    /// Whether the player needs VE-60SNA for the next mission and has none. Reads the flags anew, as the garage may
    /// have turned one on just before its menu opened.
    fn needle_due(&self, data: u64) -> bool {
        pool::needle_due(|flag| self.game.flag_is_on(flag))
            && Inventory::read(&Process, data)
                .is_some_and(|i| pool::draw_needle(|p| i.items.contains_key(&p), 0).is_some())
    }

    /// Resets the parts of a new game or playthrough. Returns whether other parts have to wait for that.
    fn run_reset(&mut self) -> bool {
        /// Where these are on 1.09.1, in case other functions look the same.
        const EQUIP_AT: u64 = 0x46_E9F0;
        const REMOVE_ITEM_AT: u64 = 0x47_5150;
        let Some((award, game_data)) = self.game.award().zip(self.game.game_data_man()) else {
            return false;
        };
        if self.missed_swap(game_data) {
            start::first_visit();
        }
        if std::mem::take(&mut self.reset_due) && start::reset_parts() {
            log!("RESET: the parts go back to the starter kit");
        }
        let functions = self
            .game
            .known(EQUIP, EQUIP_AT)
            .zip(self.game.known(REMOVE_ITEM, REMOVE_ITEM_AT));
        let functions = functions.map(|(equip, remove)| StartFunctions { equip, remove });
        let reset = Reset {
            award,
            game_data,
            functions,
        };
        reset.step(popup::on_game_thread)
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
        } else if start::reset_parts() {
            log!("F4: the parts go back to the starter kit");
        } else {
            log!("F4: ignored, a reset is running");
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
