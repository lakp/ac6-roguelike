//! The game's copy protection, Arxan. It checks the game's code now and then and puts changed
//! functions back, unless me3 disables it.

use crate::module::GameModule;
use ac6rl_core::pattern::Pattern;

/// How the checks that were found start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Checks {
    /// With `test rsp, 0xF`, which compilers have no use for. A few of these are not checks, and
    /// me3 leaves them alone.
    pub intact: usize,
    /// With the jump that me3 writes over the first five of its seven bytes.
    pub disabled: usize,
}

impl Checks {
    pub fn active(self) -> bool {
        self.intact > self.disabled
    }
}

pub fn checks(module: &GameModule) -> Checks {
    let mut checks = Checks::default();
    for range in &module.code {
        let code = GameModule::copy(range);
        let count = |pattern| Pattern::parse(pattern).map_or(0, |p| p.find_all(&code).len());
        checks.intact += count("48 F7 C4 0F 00 00 00");
        // After `push 0x10`, like the original.
        checks.disabled += count("6A 10 E9 ?? ?? ?? ?? 00 00");
    }
    checks
}
