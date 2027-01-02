//! What the public build has in place of `diagnostics`: the same functions, none of which does anything.

use crate::game::Game;
use ac6rl_core::config::Config;
use ac6rl_core::flags::Snapshot;
use ac6rl_core::pause::Opening;
use ac6rl_game::health::Hit;
use ac6rl_game::module::GameModule;
use ac6rl_game::story::Story;

pub struct Recorder;

impl Recorder {
    pub fn new(_: &Config) -> Self {
        Self
    }
    pub fn before_start(&mut self, _: &GameModule, _function: u64) {}
    pub fn before_hooks(&mut self, _: &Game) {}
    pub fn deaths(&mut self, _handler: Option<u64>, _: Option<Story>) {}
    pub fn install(&mut self, _: &Game) {}
    pub fn commands(&self) -> impl Fn(i32, &dyn Fn() -> Vec<Option<i32>>) + Send + Sync + use<> {
        |_, _| {}
    }
    pub fn failure_menu(&self, _: &GameModule) -> impl Fn([u64; 4], Vec<u64>, Option<i32>) + Send + Sync + use<> {
        |_, _, _| {}
    }
    pub fn menus(&self, _: &GameModule) -> impl Fn(u64, Option<i32>, Opening) + Send + Sync + use<> {
        |_, _, _| {}
    }
    pub fn windows(&self, _: &GameModule) -> impl Fn(&str, u64, u64, u64) + Send + Sync + use<> {
        |_, _, _, _| {}
    }
    pub fn follow(&mut self, _: &Game, _restarting: bool) {}
    pub fn arrived(&mut self, _: &Game) {}
    pub fn poll(&mut self, _: &Game, _flags: Option<&Snapshot>) {}
    pub fn marker(&mut self, _: &Game) {}
}

pub fn hits() -> impl Fn(Hit) + Send + Sync {
    |_| {}
}
