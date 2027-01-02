//! Everything that can be built and tested without the game.
//!
//! Code that reads game structures goes through [`memory::Memory`], so tests can
//! hand it a fake address space.

pub mod catalogue;
pub mod chest;
pub mod config;
pub mod esd;
pub mod flags;
pub mod garage;
pub mod inventory;
pub mod item;
pub mod ledger;
pub mod loghunt;
pub mod memory;
pub mod menus;
pub mod mission;
pub mod params;
pub mod pattern;
pub mod pause;
pub mod photo;
pub mod pool;
pub mod reset;
#[cfg(feature = "diagnostics")]
pub mod script;
mod slot;
pub mod start;
pub mod sync;
pub mod tuning;
pub mod watch;
pub mod windows;
pub mod wipe;
