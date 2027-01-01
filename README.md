# ac6-roguelike

A roguelike mode for Armored Core VI: Fires of Rubicon, as a DLL loaded by
[me3](https://github.com/garyttierney/me3). Built on Linux, for use under Proton or Windows.

**Current state: testing build.** These rules of [docs/design.md](docs/design.md) work:

- A new game starts with the JAILBREAK frame. The first visit to the garage swaps all weapons for a random one.
- Winning a story mission, other than the first, gives a random part you do not own, with a popup in the garage. The number of parts and the
  odds for weapons, frame parts and internals are set under `[rewards]` in `ac6-roguelike.ini`.
- Chests, Loghunt rewards and arena rewards that hold a part give random parts instead. How many is set in the same
  place.
- After an ending, when the next playthrough begins, all parts go back to the starter kit and one random weapon.
  Everything else is kept. If you quit before that is done, it happens when you next load that save.
- The shop, training missions and mission replay stay locked, unless `lock_menus` is off under `[debug]`.
- The game no longer gives parts for free (ALBA, MELANDER C3, VE-60SNA and so on). That includes the parts of DLCs.
- If the next mission is Destroy the Ice Worm and you own no VE-60SNA, the reward before it is one, left or right.

The build also records what the game does, for the rules still to come, and has keys that speed up testing.

## Running it

1. Back up your save folder.
2. Unzip `ac6-roguelike.zip` anywhere and keep its files together.
3. Launch the profile from that folder:

   ```bash
   me3 launch -p ac6-roguelike.me3
   ```

me3 copies your save to `AC6Roguelike.sl2` the first time and uses only the copy afterwards.
The profile keeps the game offline.

If you use a profile of your own, it needs this line. Without it the game's copy protection, Arxan, keeps running and
undoes the mod's changes to the game's functions after a while. The log warns about it.

```toml
disable_arxan = true
```

| Key | Does |
|---|---|
| **F1** | Awards a random part you do not own, in the garage or during a mission. Its popup shows in the garage |
| **F2** | Wins the current mission, once you have control of your AC |
| **F3** | Toggles enemies that die in one hit. Allies die in one hit too |
| **F4** | Resets your parts in the garage, as an ending does |
| **F9** | Adds a numbered marker to the log, along with everything currently known |

The log is `ac6-roguelike.log`, next to the DLL; the one before it is kept as
`ac6-roguelike.previous.log`. It holds game data only: no account details or file paths.

During missions and arena fights, the pause button opens photo mode instead of the pause menu, except in Illegal Entry. Set `block_pause_menu = false`
to have it. Quitting or restarting then costs nothing.

Failing a mission or losing an arena fight starts the story anew, in the garage after Illegal Entry, and resets your parts. There is no
failure menu, no results screen and no COAM. Back up your save before you try it.

With `wipe_ng_plus_progress = true`, this also goes back to the first playthrough, clears the endings seen, the arena, Loghunt and OS Tuning,
takes all OST chips, and closes the chests that hold parts again. It cannot be undone. COAM, archive data, paint, emblems and AC designs are
always kept.

If the game crashes, set `hook_grants = false` in `ac6-roguelike.ini` and try again. The popups, photo mode instead of the pause menu, and the reset after a
lost arena fight need that setting.

The build also saves these files next to the log. All contain parts of the game, so do not commit or publish them:

- `ac6-roguelike.scripts.txt`: the scripts of each mission you play, saved 10 seconds after it loads.
- `ac6-roguelike.machines.txt`: the state machines that run each mission you play.
- `ac6-roguelike.code.txt`: the machine code of functions that add items, show menus, or reset what a save holds.
- `ac6-roguelike.menus.txt`: how the failure menu is put together, and the pause menu if it is not blocked.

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
| `docs` | [design.md](docs/design.md): rules, settings and plans. [internals.md](docs/internals.md): how it works |
| `tools` | Packaging and the Wine smoke test |
