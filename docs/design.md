# Design

What the mod does, for App Ver. 90, Regulation Ver. 1.09.1. How it does it is in [internals.md](internals.md),
and the build for developers in [diagnostics.md](diagnostics.md).

- [Rules](#rules)
- [Settings](#settings)
- [Status](#status)
- [Version 0.17.0](#version-0170)

## Rules

### A run

1. **Start.** A new game starts with the JAILBREAK frame.
2. **First garage visit.** After Illegal Entry, the player has the starter kit and one random weapon, both on the AC. Illegal
   Entry gives no reward.
3. **Winning any other mission** gives random parts the player does not own.
4. **Reaching an ending** resets the parts to the starter kit and one random weapon, both on the AC. Everything else
   is kept.
5. **A death** resets the parts in the same way, and the story starts again in the garage after Illegal Entry.

| Term | Meaning |
|---|---|
| Starter kit | JAILBREAK head, core, arms and legs, BST-G1/P10 booster, FCS-G1/P01, AG-J-098 JOSO generator |
| Random starting weapon | Any weapon but a shield. EULE/60D counts as a weapon. KYORIKU is left out, as it does no damage, and VE-60LCA, as the starter kit cannot power it |
| Death | Failing a mission in any way, or losing an arena fight. Not Illegal Entry, see [Death](#death) |
| Full wipe | What a death does with `wipe_ng_plus_progress = true` |

### Where parts come from

| Source | How many | Popup |
|---|---|---|
| Story mission won, except Illegal Entry | `parts_per_mission` | Large, as soon as the garage's menu can be used |
| Chest that holds a part | `parts_per_chest` | Small as it opens, large on the results screen |
| Loghunt reward that is a part | `parts_per_loghunt_reward` | Large, on the results screen |
| First win against Freud, NIGHTFALL, STEEL HAZE ORTUS, HAL 826 or Ayre | `parts_per_arena_reward` | Large, on the results screen |
| Start of a run | One weapon | Large, in the garage |

- **Nothing else gives parts.** ALBA, MELANDER C3, VE-60SNA and every other part that the unmodded game gives for free, in the
  story, for training or with a DLC, only come from these sources. The mod blocks the game's ways of
  giving them.
- **Everyone can get C3 parts,** with or without the DLC.
- **Left and right versions** of a weapon are separate parts.
- Chests that hold anything else are unchanged, and other arena wins give no part.

### How a random part is chosen

1. `balance_slots` is how often a part is balanced, in percent. A balanced part goes to the slot with the fewest owned parts,
   of all 11. If several have the fewest, one of them is picked at random.
2. One of the parts left that the player does not own is drawn, for that slot or for any. All are equally likely.

With `ignore_starting_parts`, the frame and internal parts of the starter kit do not count as owned in step 1. The starting
weapon always does. Slots of which the player owns everything are skipped, and when nothing is left at all, rewards stop.

**Why there is balancing.** The pool has 194 weapons, but only 84 frame parts and 36 internals. If every part were equally
likely, players would end a playthrough with little choice for frame and internals. Simulated for 36 rewards, with
`ignore_starting_parts = true` except in the last row. The choices include the starter kit:

| `balance_slots` | Choices per weapon slot | Choices per frame slot | Choices per internal slot | Runs in which a frame or internal slot has 2 choices or fewer | Runs with no weapon in the first 3 parts |
|---|---|---|---|---|---|
| 0 | 5.9 | 3.4 | 2.3 | 99% | 5% |
| 25 | 4.9 | 3.7 | 3.2 | 36% | 9% |
| 50 | 4.1 | 4.0 | 3.9 | 1% | 14% |
| 75 | 3.6 | 4.3 | 4.2 | 0% | 21% |
| 100 | 3.4 | 4.4 | 4.4 | 0% | 29% |
| 50, `ignore_starting_parts = false` | 4.6 | 3.7 | 3.5 | 4% | 1% |

### VE-60SNA before the Ice Worm

VE-60SNA is a random part like any other, but the mission Destroy the Ice Worm needs one. If that mission is next and the
player owns neither the left nor the right version:

- The first part of the mission reward is one of the two, at random. Any further parts are random as usual.
- This holds in every playthrough, and even if no reward is due, as with `parts_per_mission = 0`.

### Death

- There is no failure menu, no results screen and no COAM. The player returns to the garage at once.
- Failing Illegal Entry is not a death: the game's own failure menu opens.
- Restarting or quitting from the pause menu costs nothing. It takes `pause_button = pause_menu`.
- Closing the game to avoid a death is ignored. The mod keeps no record of deaths.

| | `wipe_ng_plus_progress = false` | `wipe_ng_plus_progress = true` (full wipe) |
|---|---|---|
| Parts | Reset | Reset |
| Story | Start of the current playthrough | Start of the first playthrough |
| Endings seen | Kept | Cleared |
| Chests that hold parts | Stay open | Closed again |
| Arena record, Loghunt | Kept | Cleared |
| OS Tuning, with the core expansions | Kept | Cleared, without a refund |
| OST chips | Kept | 0 |
| COAM | Kept | Kept |
| Archive data, paint, emblems, AC designs, online name plates | Kept | Kept |

### Pause button

`pause_button` decides what the button does during missions and arena fights:

| Value | The button |
|---|---|
| `nothing` (default) | Does nothing, apart from the game's sound. There is no way to pause |
| `photo_mode` | Opens photo mode, which confirm closes |
| `pause_menu` | Opens the pause menu, as in the unmodded game |

Illegal Entry always has its pause menu. The pause menu itself is never changed.

### Locked menus

The shop, training and mission replay stay locked, and their entries are hidden. The game still announces them with its
voice messages and popups.

`unlock_all = true` is for testing. OS Tuning, the arena with all 41 opponents, and the replay of every mission are open
from the first visit to the garage. The shop and training stay locked. OST chips still have to be won. The save does not keep
this: with `false`, they are locked again until the game unlocks them.

### What the mod leaves alone

- The AC that mission 4200 lends the player. Only the loadout of Illegal Entry is changed.
- The save file. There are no snapshots of it, and resets use the game's own functions.

## Settings

| Section | Setting | Default | Meaning |
|---|---|---|---|
| `[gameplay]` | `pause_button` | `nothing` | `nothing`, `photo_mode` or `pause_menu`, see [Pause button](#pause-button) |
| | `wipe_ng_plus_progress` | `false` | A death is a full wipe, see [Death](#death) |
| `[rewards]` | `parts_per_mission` | 1 | Any whole number. 0 gives none |
| | `parts_per_chest` | 1 | The same. With 0, these chests are empty |
| | `parts_per_loghunt_reward` | 1 | The same |
| | `parts_per_arena_reward` | 1 | The same |
| | `balance_slots` | 50 | How often a part is balanced, in percent, from 0 to 100, see [How a random part is chosen](#how-a-random-part-is-chosen) |
| | `ignore_starting_parts` | `true` | The starting frame and internal parts do not count for balancing |
| `[debug]` | `log` | `true` | Writes `ac6-roguelike.log`, one file that starts anew with each session. The developer build always does |
| | `keys` | `false` | Turns on the keys below |
| | `unlock_all` | `false` | Opens OS Tuning, the whole arena and every replay from the start, see [Locked menus](#locked-menus) |

If a setting is missing, unknown or makes no sense, the mod writes the file anew when the game starts:

- Valid settings keep their values. Missing ones are added with their defaults, and so are those that made no sense.
  Unknown ones are removed.
- The descriptions are those of the current version. Comments of the player are lost, and there is no backup.
- The log names every change, with the old value of what was removed or replaced. With `log = false`, nothing is reported
  anywhere.
- If there is no file, a new one is made. If it cannot be written, the game starts with the same settings anyway.
- A file without any of these problems is not touched.
- UTF-8 and UTF-16 files can be read. The repaired file is UTF-8.

| Debug key | Does |
|---|---|
| F1 | Gives a random part |
| F2 | Wins the current mission |
| F3 | Makes enemies and allies die in one hit, or stops that |
| F4 | Resets the parts in the garage, as an ending does |
| F9 | Adds a numbered marker to the log |

The developer build has a further section, `[diagnostics]`, see [diagnostics.md](diagnostics.md).

## Status

1.0.0 was tried in the game: missions, an ending, a chest, Loghunt, C3 parts as rewards, and the log turned off. So was
1.0.1: missions, a chest, Loghunt, F1, and a failed mission in NG+ with a full wipe. And so was the developer build of 1.2.0:
a new game, missions, chests, Loghunt, arena rewards, a VE-60SNA before the Ice Worm, photo mode, and failed missions with and
without a full wipe.

| Feature | Since | Tried in the game |
|---|---|---|
| Random parts for missions, free parts blocked | 0.9.0 | Over a whole playthrough. Parts of DLCs are blocked since 0.14.2, in a new way since 1.0.0 |
| Number of parts | 0.10.0 | Yes |
| Random parts from chests and Loghunt | 0.11.1 | With 0 to 8 parts |
| Arena rewards | 0.12.0 | Yes, all five opponents |
| JAILBREAK start, random starting weapon | 0.12.1 | Yes |
| Locked menus | 0.13.0 | Yes |
| Reset after an ending | 0.14.0 | Yes |
| Death in a mission and in the arena | 0.15.0 | Yes, also failing without being destroyed. No results or COAM since 0.16.1 |
| Photo mode on the pause button | 0.15.1 | Yes |
| Full wipe | 0.16.1 | Yes, with OS Tuning at its highest, all core expansions and 50 OST chips. OS Tuning is only reset since 1.1.0 |
| VE-60SNA at random, and before the Ice Worm | 0.16.1 | Yes, in NG+ |
| `pause_button` with three values | 0.17.0 | Yes |
| Public build without diagnostics | 0.17.0 | New game, mission and arena rewards, and a failed mission in NG+ |
| Log that can be turned off | 1.0.0 | Yes |
| `unlock_all` | 1.1.1 | Yes, OS Tuning, arena fights in any order, and replays of missions that were never cleared |
| `balance_slots` in percent, `ignore_starting_parts` | 1.2.0 | Yes, with 50 and 100, and both ways of counting the starting parts |
| Repair of the `.ini` | 1.2.0 | An unknown setting was removed, and a file without problems was left alone |
| Random starting weapon is put on the AC | 1.3.0 | Yes, after Illegal Entry, after a failed mission and with F4, for both arms and both sides of the back. Also after a full wipe in NG+ with 311 parts to remove and every part of the AC to swap. Not after an ending |

**Shelved:** random parts for the first win against every arena opponent (`parts_per_arena_win`).

**Dropped:** skipping the voice messages and popups about locked menus, and renaming or hiding options of the pause menu.

## Version 0.17.0

The first version meant for players. What is different from 0.16.1:

| | 0.16.1 | 0.17.0 |
|---|---|---|
| Pause button | `block_pause_menu`, `true` or `false`. `true` opens photo mode | `pause_button`, with three values. `nothing` is the default |
| Debug keys | On by default. F9 always works | F1 to F4 and F9, all off by default |
| Diagnostics | Saves the game's code, scripts and state machines, and logs changes to flags and memory | Only in the developer build, which is not published. The public DLL does not contain them |
| `[diagnostics]` | Also holds technical settings, such as waiting times | Only in the developer build, with three settings left. The others are built in, and popups are always on |
| Log | Everything | Versions, settings, rewards, resets, warnings and errors |
| Other game versions | No warning | The log warns that the version is not tested. What cannot be found with certainty stays off |
| README | For testers | For players |

Settings from an older `.ini` that no longer exist are reported in the log and ignored.

## Version 1.0.0

- The game no longer tries to give the MELANDER C3 parts on each visit to the garage: the mod empties its list of them.
- The new setting `log` under `[debug]` turns the log off.
- There is one log. The one before it is no longer kept.

## Version 1.0.1

Plays like 1.0.0. The code for garage visits, rewards, resets and full wipes was rearranged and has tests of its own. What
is different when something goes wrong:

- A full wipe checks that it has found everything before it begins. If something is missing, only the parts are reset.
- Missions give no parts and parts are not reset if the game's windows cannot be followed, which can only happen with
  another version of the game. Before, parts were then given in a way that could disturb the game.
- F1 gives its part on the game's own thread. F4 starts over if a reset is under way.

## Version 1.1.1

- A full wipe now resets OS Tuning and removes the core expansions. Before, it missed both, and cleared the name plates of
  the online arena instead. A save that still has its upgrades loses them at the next full wipe.
- The new setting `unlock_all` under `[debug]` opens OS Tuning, the whole arena and the replay of every mission from
  the start.
- The setting `lock_menus` is gone. The shop and training are always locked, and mission replay is unless `unlock_all` is on.

## Version 1.2.0

- `balance_slots` is a number from 0 to 100, and looks at all slots at once. The new setting `ignore_starting_parts` leaves the
  starting frame and internal parts out of the count.
- The settings `weapon_odds`, `frame_odds` and `internal_odds` are gone.
- The mod repairs an `.ini` that does not fit its version. `balance_slots = true` or `false` from an older one becomes 50.
- The testing key F1 does nothing before the first garage visit, where the starting weapons are swapped.

## Version 1.3.0

- The random weapon is put on the AC, in the garage after Illegal Entry and after every reset. Before, the player had to do that
  in Assembly.

## Version 1.3.1

- The random starting weapon is never KYORIKU, which does no damage. It can still come from every other source of parts.
