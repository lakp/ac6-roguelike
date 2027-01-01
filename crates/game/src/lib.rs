//! Bindings to the running game. Windows only; the game runs as a Windows process under Proton too.
#![cfg(windows)]

pub mod arena;
#[cfg(feature = "diagnostics")]
pub mod calls;
#[cfg(feature = "diagnostics")]
pub mod capture;
pub mod chest;
pub mod commands;
#[cfg(feature = "diagnostics")]
pub mod crash;
pub mod extent;
pub mod game_thread;
pub mod grants;
pub mod health;
pub mod hook;
pub mod locate;
pub mod loghunt;
#[cfg(feature = "diagnostics")]
pub mod menu;
pub mod module;
#[cfg(feature = "diagnostics")]
pub mod objects;
pub mod popup;
pub mod process;
pub mod protection;
pub mod records;
pub mod replay;
#[cfg(feature = "diagnostics")]
pub mod scripts;
pub mod start;
pub mod story;
pub mod trace;
pub mod window;
