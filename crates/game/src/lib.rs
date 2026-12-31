//! Bindings to the running game. Windows only; the game runs as a Windows process under Proton too.
#![cfg(windows)]

pub mod grants;
pub mod locate;
pub mod module;
pub mod process;
pub mod trace;
pub mod window;
