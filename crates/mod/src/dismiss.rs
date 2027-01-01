//! Closes a popup that does not react to the player.

use crate::{detail, log};
use ac6rl_game::popup;
use ac6rl_game::window::AnyButton;
use std::time::{Duration, Instant};

/// Presses right after a popup opens are not meant for it.
const SETTLE: Duration = Duration::from_millis(700);
/// How long the game has to close it by itself after a press.
const GRACE: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
pub struct Dismisser {
    button: AnyButton,
    /// The open popup, since when, and when a button was pressed.
    open: Option<(u64, Instant, Option<Instant>)>,
}

impl Dismisser {
    pub fn step(&mut self) {
        let Some(number) = popup::current() else {
            self.open = None;
            return;
        };
        let pressed = self.button.pressed();
        let (_, since, press) = match &mut self.open {
            Some(open) if open.0 == number => open,
            other => other.insert((number, Instant::now(), None)),
        };
        if pressed && press.is_none() && since.elapsed() > SETTLE {
            detail!("popup: a button was pressed");
            *press = Some(Instant::now());
        }
        if press.take_if(|p| p.elapsed() > GRACE).is_some() {
            log!("popup: the game did not close it, closing it now");
            popup::close(number);
        }
    }
}
