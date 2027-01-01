# ac6-roguelike

A roguelike mode for Armored Core VI: Fires of Rubicon. You start with little, every mission you win gives a random part, and a death takes
them all away.

Made for App Ver. 90, Regulation Ver. 1.09.1. It is a DLL loaded by [me3](https://github.com/garyttierney/me3), for Windows or for Proton on
Linux.

## The rules

- **Start:** a new game begins with the JAILBREAK frame. On your first visit to the garage, after Illegal Entry, all your weapons are swapped for
  a random one.
- **Winning a mission** gives a random part that you do not own. So do chests, Loghunt rewards and arena rewards that hold a part
  in the unmodded game.
- **Nothing else gives parts.** The shop, training and mission replay are locked, and the game no longer gives parts for free.
- **Death:** if you fail a mission or lose an arena fight, you lose your parts, and the story starts over in the garage after Illegal
  Entry. Failing Illegal Entry itself is not a death.
- **Reaching an ending** also resets your parts. Everything else carries over to the next playthrough.
- **The Ice Worm:** if that mission is next and you own no VE-60SNA, your next part is one.

COAM, archive data, paint, emblems and AC designs are always kept. [docs/design.md](docs/design.md) has the rules in full.

## Installing

1. Install [me3](https://github.com/garyttierney/me3).
2. **Back up your save.** Copy this folder somewhere safe:
   - Windows: `%APPDATA%\ArmoredCore6`
   - Proton: `steamapps/compatdata/1888160/pfx/drive_c/users/steamuser/AppData/Roaming/ArmoredCore6` in your Steam library
3. Unzip the mod anywhere and keep its files together.
4. Launch the profile from that folder:

   ```bash
   me3 launch -p ac6-roguelike.me3
   ```

5. Start a new game.

The first time, me3 copies your save to `AC6Roguelike.sl2`, and the mod only uses that copy. Your normal save stays as it is for playing
without the mod. The profile keeps the game offline.

If you use a profile of your own, it needs this line. Without it, the game undoes the mod's changes after a while:

```toml
disable_arxan = true
```

## Settings

They are in `ac6-roguelike.ini`, next to the DLL, and count from the next start of the game.

| Section | Setting | Default | Meaning |
|---|---|---|---|
| `[gameplay]` | `pause_button` | `nothing` | What the pause button does in missions and arena fights: `nothing`, `photo_mode` or `pause_menu`. With `nothing`, there is no way to pause. Illegal Entry always has its pause menu |
| | `wipe_ng_plus_progress` | `false` | With `true`, a death also takes you back to the first playthrough and resets the endings seen, arena, Loghunt, OS Tuning, OST chips and the chests that hold parts. This cannot be undone |
| `[rewards]` | `parts_per_mission` | 1 | Parts for each mission won |
| | `parts_per_chest` | 1 | Parts for each chest that holds one |
| | `parts_per_loghunt_reward` | 1 | Parts for each Loghunt reward that is one |
| | `parts_per_arena_reward` | 1 | Parts for each of the five arena opponents that give one |
| | `weapon_odds`, `frame_odds`, `internal_odds` | 40, 35, 25 | How likely each kind of part is, compared to the others |
| | `balance_slots` | `true` | Favors the slots you own the fewest parts for |
| `[debug]` | `log` | `true` | Writes a log next to the DLL, anew with each start of the game |
| | `keys` | `false` | Turns on the keys below |
| | `lock_menus` | `true` | Keeps the shop, training and mission replay locked |

| Key for testing | Does |
|---|---|
| F1 | Gives a random part, in the garage or during a mission. Its popup shows in the garage |
| F2 | Wins the current mission |
| F3 | Makes enemies and allies die in one hit, or stops that |
| F4 | Resets your parts in the garage, as an ending does |
| F9 | Adds a numbered marker to the log |

## If something goes wrong

Look into `ac6-roguelike.log`, next to the DLL, for lines with `WARNING` or `ERROR`. Each start of the game
starts it anew, so copy it before you play again. It tells about your settings, rewards and resets, and contains no account
details or file paths. With `log = false`, there is none.

With another version of the game, the log says that it was not tested. What the mod cannot find with certainty then stays off.

To remove the mod, start the game without the profile.

## For developers

Building needs a stable Rust toolchain and mingw-w64 (`gcc-mingw-w64-x86-64` on Debian and Ubuntu).

```bash
rustup target add x86_64-pc-windows-gnu
```

| Command | Does |
|---|---|
| `tools/package.sh` | Builds the public version and zips it into `target/` |
| `tools/package.sh --diagnostics` | The same for the developer build, which also records what the game does. Do not publish it, see [docs/diagnostics.md](docs/diagnostics.md) |
| `cargo test -p ac6rl-core` | Tests the platform-independent logic |
| `tools/smoke-test.sh` | Needs `wine` and `xvfb`. Loads both builds into a stand-in for the game and checks their logs |

| Path | Contents |
|---|---|
| `crates/core` | Settings, part catalogue, rules, decoding of game data. No platform code |
| `crates/game` | Memory access, function lookup and hooks for the running game |
| `crates/mod` | The DLL. `src/diagnostics` is only in the developer build |
| `dist` | Settings files and me3 profile |
| `docs` | [design.md](docs/design.md): rules, settings and plans. [internals.md](docs/internals.md): how it works. [diagnostics.md](docs/diagnostics.md): the developer build |
| `tools` | Packaging and the Wine smoke test |
