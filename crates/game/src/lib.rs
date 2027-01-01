//! Bindings to the running game. Windows only; the game runs as a Windows process under Proton too.
#![cfg(windows)]

pub mod capture;
pub mod chest;
pub mod commands;
pub mod crash;
pub mod grants;
pub mod health;
pub mod hook;
pub mod locate;
pub mod loghunt;
pub mod menu;
pub mod module;
pub mod objects;
pub mod popup;
pub mod process;
pub mod protection;
pub mod records;
pub mod scripts;
pub mod start;
pub mod story;
pub mod trace;
pub mod window;
