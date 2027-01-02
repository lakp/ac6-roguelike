# Diagnostics

The developer build of the mod follows the same rules as the public one, and also records what the game does. Use it to find
out how the game works, for example after an update.

**Do not publish the developer build's files.** The ones it writes contain parts of the game: its code, scripts and menus.
`.gitignore` leaves them out of the repository. Publish only the zip that `tools/package.sh` makes without options.

## Building

```bash
tools/package.sh --diagnostics
```

This writes `target/ac6-roguelike-<version>-dev.zip`. Its `.ini` is set up for testing: `pause_button = pause_menu`,
`wipe_ng_plus_progress = true`, `log = true`, `keys = true` and `unlock_all = true`. These are also the defaults of this build. The file is
[`dist/ac6-roguelike-dev.ini`](../dist/ac6-roguelike-dev.ini), and it has one more section:

| `[diagnostics]` | Default | Meaning |
|---|---|---|
| `hook_grants` | `true` | Hooks the functions that add items and make menus, and logs who calls them. Try `false` if the game crashes |
| `save_code` | `true` | Saves the machine code of functions |
| `save_scripts` | `true` | Saves the scripts and state machines of each mission visited. Try `false` if the game stutters a few seconds into a mission |

## Files

All are next to the DLL. They start anew with each session, so copy what you want to keep.

| File | One line for each | Contents |
|---|---|---|
| `ac6-roguelike.log` | Event | See below. Written even with `log = false` |
| `ac6-roguelike.code.txt` | Function | Offset from the start of the game's module, and the bytes, both in hex. Any x86-64 disassembler reads them |
| `ac6-roguelike.scripts.txt` | Event script (EMEVD) | What prompted the search (mission row or `marker`), address, bytes |
| `ac6-roguelike.machines.txt` | State machine (ESD) | Name, address, bytes as the game holds them in memory |
| `ac6-roguelike.menus.txt` | Object | The objects behind the pause menu and failure menu, after a line with the menu's number and name |

Scripts are saved 10 seconds after a mission loads, and on F9. Each script and machine is saved once per session.

## Reading the log

Each line starts with the seconds since the DLL was loaded. `+0x…` is an offset from the start of the game's module.

| Line | Meaning |
|---|---|
| `NAME: ok`, `NOT FOUND`, `AMBIGUOUS` | Whether the pattern for a function still finds it, and its first bytes. Look here first after an update |
| `params: …` | The rows of the game's tables that the mod depends on |
| `FLAG 3409 ON  <…>` | An event flag changed. Known ones have a label |
| `FLAGS … changed at once` | More than 150 did, as when a save loads |
| `INVENTORY` | A number of items changed |
| `DATA GameDataMan+0x170: 0 -> 1` | A value in one of the watched objects changed |
| `FLOW` | The same for the object that decides what follows a mission |
| `COMMAND 225 [1, 0, 1]` | A state machine ran a command, with these values |
| `CALL AddItem … from … < …` | The game added an item. The callers follow, innermost first |
| `WINDOW`, `MENU` | A menu opened, or is about to, and what made it |
| `KEPT` | What a death changed, before the parts are reset |
| `PLAYER: AP is 0` | The player's AC was destroyed |
| `ARENA` | A fight ended, and whether its results were shown. Or the list of opponents opened, and what locks each |
| `REPLAY` | The missions that the replay list shows, and the marks of each mission in the save: 1 offered, 2 cleared, 16 seen |
| `FAULT` | The game's code accessed memory it should not have. Often harmless, unless the log ends there |

What changes often is muted after a number of lines. **F9** adds a marker, logs all known values, and lets the log show
muted ones again. Press it right before something you want to study.

## In the code

- Everything is behind the Cargo feature `diagnostics`, which is off by default.
- `crates/mod/src/diagnostics/` holds the recording. The rules only know its `Recorder`. In the public build,
  `crates/mod/src/no_diagnostics.rs` takes its place, with the same functions, all of them empty. A function added to one has
  to be added to the other.
- `log!` writes to the log of both builds, `detail!` only to the developer build's.
- Patterns that only the recording needs are in `MORE_SITES` in `crates/game/src/locate.rs`.
- `tools/smoke-test.sh` tests both builds, and checks that the public DLL has nothing of this in it.
