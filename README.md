# ac6-roguelike

A roguelike mode for Armored Core VI: Fires of Rubicon, as a DLL loaded by
[me3](https://github.com/garyttierney/me3). Built on Linux, for use under Proton or Windows.

**Current state: diagnostic build.** It records what the game does, so we can confirm the
functions and flags the real mod needs on game version 1.09.1, and has keys that speed up testing. The rules in
[docs/design.md](docs/design.md) are not implemented yet.

## Running the diagnostic build

1. Back up your save folder.
2. Unzip `ac6-roguelike.zip` anywhere and keep its files together.
3. Launch the profile from that folder:

   ```bash
   me3 launch -p ac6-roguelike.me3
   ```

me3 copies your save to `AC6Roguelike.sl2` the first time and uses only the copy afterwards.
The profile keeps the game offline.

| Key | Does |
|---|---|
| **F1** | Awards a random part you do not own. Only works in the garage; close all menus first |
| **F2** | Tries to win the current mission. Experimental, see below |
| **F3** | Toggles enemies that die in one hit, except ACs. Press it in the garage, before you sortie |
| **F9** | Adds a numbered marker to the log, along with everything currently known |

F2 reports a mission's last objective as done. It knows the objectives of five missions from recorded wins: Destroy the
Weaponized Mining Ship, Operation Wallclimber, Attack the Watchpoint, Retrieve Combat Logs and Investigate BAWS Arsenal
No. 2. It guesses at 12 more, listed in `crates/core/src/mission.rs`, and does nothing in the rest. The log says how far
it got.

The log is `ac6-roguelike.log`, next to the DLL; the one before it is kept as
`ac6-roguelike.previous.log`. It holds game data only: no account details or file paths.

If the game crashes, set `hook_grants = false` in `ac6-roguelike.ini` and try again.

The build also saves two files next to the log. Both contain parts of the game, so do not commit or publish them:

- `ac6-roguelike.scripts.txt`: the scripts and state machines of each mission you play, saved 10 seconds after it loads.
- `ac6-roguelike.code.txt`: the machine code of functions that add items or reset the player.

## Building

Needs a stable Rust toolchain and mingw-w64 (`gcc-mingw-w64-x86-64` on Debian and Ubuntu).

```bash
rustup target add x86_64-pc-windows-gnu
tools/package.sh
```

| Command | Does |
|---|---|
| `cargo test` | Tests the platform-independent logic |
| `cargo dll` | Builds just the DLL |
| `tools/smoke-test.sh` | Needs `wine` and `xvfb`. Loads the DLL into a stand-in for the game under Wine and checks its log |

## Layout

| Path | Contents |
|---|---|
| `crates/core` | Config, part catalogue, decoding of game data. No platform code |
| `crates/game` | Memory access, function lookup and hooks for the running game |
| `crates/mod` | The DLL |
| `dist` | Settings file and me3 profile |
| `tools` | Packaging and the Wine smoke test |
