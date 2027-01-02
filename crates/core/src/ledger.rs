//! The rewards that the player has earned and not got yet, and those given since the save was loaded.

use crate::config::Rewards;
use crate::flags::Snapshot;
use crate::item::ItemId;
use crate::loghunt::{Given, Reached, Reward, Sources};
use crate::mission::FIRST_MISSION;
use crate::mission::Wins;

/// Something to give, with a name for what it is given for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gift {
    Part(&'static str, ItemId),
    /// A number of random parts, at least one.
    Random(&'static str, u32),
}

impl Gift {
    fn random(why: &'static str, parts: u32) -> Option<Self> {
        (parts > 0).then_some(Self::Random(why, parts))
    }
}

#[derive(Debug, Default)]
pub struct Ledger {
    wins: Wins,
    /// Missions won that are still to be rewarded. Some missions follow another directly.
    missions: u32,
    /// Loghunt and arena rewards that no results screen showed.
    owed: Vec<Reward>,
    /// Parts from chests for which the results screen has not shown the large popup.
    unshown: Vec<ItemId>,
    given: Given,
    sources: Sources,
    replaces_loghunt: bool,
    /// Whether a full wipe was done and no mission has begun since.
    wiped: bool,
}

/// Loghunt and arena rewards that were due without a results screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Due {
    /// They are given in the garage.
    Owed(Vec<Reward>),
    /// They only came back after a full wipe, and are not given.
    Ignored(Vec<Reward>),
}

impl Ledger {
    /// From now on, the mod gives the Loghunt and arena rewards. As long as the game does, none is ever owed.
    pub fn replace_loghunt(&mut self) {
        self.replaces_loghunt = true;
    }

    /// Says what Loghunt and arena rewards are given for. Before that, each part counts as a reward of its own.
    pub fn set_sources(&mut self, sources: Sources) {
        if self.replaces_loghunt {
            self.sources = sources;
        }
    }

    /// Notes a mission that was won. Each earns a reward, except the first: after that one the player gets a random
    /// weapon instead. Returns the number of missions to reward if there was a new win. `row` is that of the current
    /// mission in `MissionParam`.
    pub fn follow_wins(&mut self, row: i32, flags: &Snapshot) -> Option<u32> {
        if !self.wins.update(row, flags) {
            return None;
        }
        self.missions += u32::from(row != FIRST_MISSION);
        Some(self.missions)
    }

    /// Notes the parts that were put into a chest. The results screen shows them, if there is one.
    pub fn opened_chest(&mut self, parts: &[ItemId]) {
        self.unshown.extend(parts);
    }

    /// The results screen has opened.
    pub fn results_shown(&mut self) {
        self.unshown.clear();
    }

    /// The Loghunt and arena rewards to give during the results, each with a part it is for. Counts them as given.
    /// `is_set` reads a flag, if that is possible.
    pub fn during_results(
        &mut self,
        reached: &[Reached],
        is_set: impl Fn(u32) -> Option<bool>,
    ) -> Vec<(Reward, ItemId)> {
        self.given.during_results(&self.sources, reached, is_set)
    }

    /// Notes the Loghunt and arena rewards whose flags came on between two moments without a results screen.
    pub fn without_results(&mut self, old: &Snapshot, now: &Snapshot) -> Due {
        let due = self.given.without_results(&self.sources, old, now);
        // If the game still knows what was reached before a wipe, it turns these flags on again.
        if self.wiped {
            return Due::Ignored(due);
        }
        self.owed.extend(&due);
        Due::Owed(due)
    }

    /// A mission or fight has begun, or the title screen has come.
    pub fn left_garage(&mut self) {
        self.wiped = false;
    }

    /// The parts that the garage has to show, because no results screen did.
    pub fn take_unshown(&mut self) -> Vec<ItemId> {
        std::mem::take(&mut self.unshown)
    }

    /// Whether there is anything to take.
    pub fn is_empty(&self) -> bool {
        self.missions == 0 && self.owed.is_empty()
    }

    /// What to give now: what is owed, and the reward for one mission. If the player needs a `needle`, it comes in any
    /// case, and takes the place of the mission's first part.
    pub fn take(&mut self, settings: &Rewards, needle: Option<ItemId>) -> Vec<Gift> {
        let mut gifts: Vec<_> = needle
            .map(|n| Gift::Part("REWARD before the Ice Worm", n))
            .into_iter()
            .collect();
        gifts.extend(gifts_for(settings, &std::mem::take(&mut self.owed)));
        if self.missions > 0 {
            self.missions -= 1;
            let parts = settings.parts_per_mission.saturating_sub(u32::from(needle.is_some()));
            gifts.extend(Gift::random("REWARD", parts));
        }
        gifts
    }

    /// The parts are about to be reset, which the rewards so far would not survive.
    pub fn drop_pending(&mut self) {
        self.missions = 0;
        self.owed.clear();
        self.unshown.clear();
    }

    /// Another save may be loaded next.
    pub fn forget_save(&mut self) {
        self.drop_pending();
        self.given.forget();
        self.wiped = false;
    }

    /// A full wipe was done: every reward can be earned again.
    pub fn wiped(&mut self) {
        self.forget_save();
        self.wiped = true;
    }
}

/// Number of random parts for Loghunt and arena rewards.
pub fn gifts_for(settings: &Rewards, rewards: &[Reward]) -> Vec<Gift> {
    let parts = |each: u32, arena: bool| {
        let of_kind = rewards.iter().filter(|r| matches!(r, Reward::Arena(_)) == arena);
        each.saturating_mul(u32::try_from(of_kind.count()).unwrap_or(u32::MAX))
    };
    let kinds = [
        Gift::random("LOGHUNT", parts(settings.parts_per_loghunt_reward, false)),
        Gift::random("ARENA", parts(settings.parts_per_arena_reward, true)),
    ];
    kinds.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::Unlock;
    use crate::pool::Balance;

    const WON: [u32; 2] = [2_106_405_403, 2_108_605_403];
    const ALPHA: ItemId = ItemId(65_050_000);
    const NEEDLE: ItemId = ItemId(30_270_000);
    const ONE_EACH: Rewards = Rewards {
        parts_per_mission: 1,
        parts_per_chest: 1,
        parts_per_loghunt_reward: 1,
        parts_per_arena_reward: 1,
        balance: Balance {
            percent: 0,
            ignore_starting_parts: true,
        },
    };

    /// A ledger in which beating arena opponent 128 gives a part. Its flag is 6447.
    fn ledger() -> Ledger {
        let mut ledger = Ledger::default();
        ledger.replace_loghunt();
        let beaten = Unlock {
            kind: 3,
            reference: 128,
        };
        ledger.set_sources(Sources::new(&[(ALPHA.row(), beaten)]));
        ledger
    }

    fn win(ledger: &mut Ledger, row: i32, flag: u32) -> Option<u32> {
        ledger.follow_wins(row, &Snapshot::of(&[flag]))
    }

    /// The flag for the arena's reward comes on in the garage.
    fn beat_opponent(ledger: &mut Ledger) -> Due {
        ledger.without_results(&Snapshot::of(&[3122]), &Snapshot::of(&[3122, 6447]))
    }

    /// Has one of everything that can be pending.
    fn full() -> Ledger {
        let mut ledger = ledger();
        win(&mut ledger, 4030, WON[0]);
        beat_opponent(&mut ledger);
        ledger.opened_chest(&[ALPHA]);
        ledger
    }

    fn holds_nothing(ledger: &mut Ledger) -> bool {
        ledger.is_empty() && ledger.take(&ONE_EACH, None).is_empty() && ledger.take_unshown().is_empty()
    }

    #[test]
    fn rewards_one_mission_at_a_time() {
        let settings = Rewards {
            parts_per_mission: 2,
            ..ONE_EACH
        };
        let mut ledger = ledger();
        assert!(holds_nothing(&mut ledger));
        assert_eq!(win(&mut ledger, 4030, WON[0]), Some(1));
        assert_eq!(win(&mut ledger, 4030, WON[0]), None, "same win");
        assert_eq!(win(&mut ledger, 4200, WON[1]), Some(2), "no garage in between");
        assert_eq!(
            ledger.take(&settings, Some(NEEDLE)),
            [
                Gift::Part("REWARD before the Ice Worm", NEEDLE),
                Gift::Random("REWARD", 1)
            ],
            "VE-60SNA takes the place of one"
        );
        assert!(!ledger.is_empty());
        assert_eq!(ledger.take(&settings, None), [Gift::Random("REWARD", 2)]);
        assert!(holds_nothing(&mut ledger));
    }

    #[test]
    fn a_needle_does_not_wait_for_a_mission() {
        let needle = [Gift::Part("REWARD before the Ice Worm", NEEDLE)];
        assert_eq!(ledger().take(&ONE_EACH, Some(NEEDLE)), needle);
        let mut ledger = full();
        let none = Rewards {
            parts_per_mission: 0,
            parts_per_arena_reward: 0,
            ..ONE_EACH
        };
        assert_eq!(ledger.take(&none, Some(NEEDLE)), needle, "nor for the settings");
        assert!(ledger.is_empty());
    }

    #[test]
    fn what_the_game_gives_is_never_owed() {
        let mut ledger = Ledger::default();
        let beaten = Unlock {
            kind: 3,
            reference: 128,
        };
        ledger.set_sources(Sources::new(&[(ALPHA.row(), beaten)]));
        assert_eq!(beat_opponent(&mut ledger), Due::Owed(vec![]));
    }

    #[test]
    fn the_first_mission_earns_nothing() {
        let mut ledger = ledger();
        assert_eq!(win(&mut ledger, FIRST_MISSION, 2_100_105_403), Some(0), "still a win");
        assert!(holds_nothing(&mut ledger));
    }

    #[test]
    fn gives_what_no_results_screen_showed() {
        let mut ledger = ledger();
        assert_eq!(beat_opponent(&mut ledger), Due::Owed(vec![Reward::Arena(128)]));
        assert_eq!(beat_opponent(&mut ledger), Due::Owed(vec![]), "only once");
        assert_eq!(ledger.take(&ONE_EACH, None), [Gift::Random("ARENA", 1)]);
        assert!(holds_nothing(&mut ledger));

        ledger.opened_chest(&[ALPHA]);
        assert!(ledger.is_empty(), "the part was given already");
        assert_eq!(ledger.take_unshown(), [ALPHA]);
        ledger.opened_chest(&[ALPHA]);
        ledger.results_shown();
        assert!(ledger.take_unshown().is_empty());
    }

    #[test]
    fn what_the_results_gave_is_not_owed() {
        let mut ledger = ledger();
        let reached = [Reached {
            part: ALPHA,
            missing: true,
        }];
        let due = ledger.during_results(&reached, |_| Some(false));
        assert_eq!(due, [(Reward::Arena(128), ALPHA)]);
        assert_eq!(beat_opponent(&mut ledger), Due::Owed(vec![]));
    }

    #[test]
    fn a_reset_drops_all_that_is_pending() {
        let mut ledger = full();
        ledger.drop_pending();
        assert!(holds_nothing(&mut ledger));
        assert_eq!(
            beat_opponent(&mut ledger),
            Due::Owed(vec![]),
            "it was given in this save"
        );
    }

    #[test]
    fn another_save_starts_over() {
        let mut ledger = full();
        ledger.forget_save();
        assert!(holds_nothing(&mut ledger));
        assert_eq!(beat_opponent(&mut ledger), Due::Owed(vec![Reward::Arena(128)]));
    }

    #[test]
    fn a_wipe_ignores_what_comes_back_with_it() {
        let mut ledger = full();
        ledger.wiped();
        assert!(holds_nothing(&mut ledger));
        assert_eq!(beat_opponent(&mut ledger), Due::Ignored(vec![Reward::Arena(128)]));
        assert!(holds_nothing(&mut ledger));

        ledger.wiped();
        ledger.left_garage();
        let again = beat_opponent(&mut ledger);
        assert_eq!(again, Due::Owed(vec![Reward::Arena(128)]), "it was earned again");
    }

    #[test]
    fn each_kind_of_reward_has_its_own_number_of_parts() {
        let settings = Rewards {
            parts_per_loghunt_reward: 2,
            parts_per_arena_reward: 3,
            ..ONE_EACH
        };
        let rewards = [Reward::Rank(1), Reward::Arena(128), Reward::Part(ItemId(1))];
        assert_eq!(
            gifts_for(&settings, &rewards),
            [Gift::Random("LOGHUNT", 4), Gift::Random("ARENA", 3)]
        );
        assert_eq!(gifts_for(&settings, &rewards[1..2]), [Gift::Random("ARENA", 3)]);
        assert_eq!(gifts_for(&settings, &[]), []);
        let none = Rewards {
            parts_per_arena_reward: 0,
            ..settings
        };
        assert_eq!(gifts_for(&none, &rewards[1..2]), []);
    }
}
