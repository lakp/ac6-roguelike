//! The game's copy protection, Arxan. It checks the game's code now and then and puts changed
//! functions back, unless me3 disables it.

use crate::module::GameModule;

/// `test rsp, 0xF`, which every check starts with and compilers have no use for. me3 overwrites it.
const CHECK: [u8; 7] = [0x48, 0xF7, 0xC4, 0x0F, 0, 0, 0];

/// Number of checks that can still run.
pub fn active_checks(module: &GameModule) -> usize {
    let count = |range| memchr::memmem::find_iter(&GameModule::copy(range), &CHECK).count();
    module.code.iter().map(count).sum()
}
