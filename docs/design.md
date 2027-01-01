# Design

What the mod does, for App Ver. 90, Regulation Ver. 1.09.1. How it does it is in [internals.md](internals.md).

- [Rules](#rules)
- [Settings](#settings)
- [Status](#status)
- [Next version: 0.17.0](#next-version-0170)
- [Open questions](#open-questions)

The rules and settings are those of 0.17.0. What differs in the current version, 0.16.1, is listed under
[Next version](#next-version-0170).

## Rules

### A run

1. **Start.** A new game starts with the JAILBREAK frame.
2. **First garage visit.** After Illegal Entry, the player has the starter kit and one random weapon. Illegal Entry gives no
   reward.
3. **Winning any other mission** gives random parts the player does not own.
4. **Reaching an ending** resets the parts to the starter kit and one random weapon. Everything else is kept.
5. **A death** resets the parts in the same way, and the story starts again in the garage after Illegal Entry.

| Term | Meaning |
|---|---|
| Starter kit | JAILBREAK head, core, arms and legs, BST-G1/P10 booster, FCS-G1/P01, AG-J-098 JOSO generator |
| Random starting weapon | Any weapon but a shield. EULE/60D counts as a weapon. VE-60LCA is left out, as the starter kit cannot power it |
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
  story, for training or with a DLC, only come from these sources. The mod blocks the game's function that gives them.
- **Everyone can get C3 parts,** with or without the DLC.
- **Left and right versions** of a weapon are separate parts.
- Chests that hold anything else are unchanged, and other arena wins give no part.

### How a random part is chosen

1. The kind (weapon, frame or internal) is drawn by the odds.
2. With `balance_slots`, only the slots of that kind with the fewest owned parts stay in the draw, and one is picked.
3. One of the parts left that the player does not own is drawn. All are equally likely.

A kind is skipped once the player owns all of it. When nothing is left at all, rewards stop.

**Why there are odds and balancing.** The pool has 194 weapons, but only 84 frame parts and 36 internals. If every part were
equally likely, players would end a playthrough with little choice for frame and internals. Simulated for 36 rewards:

| | Weapons | Choices per frame slot | Choices per internal slot | Runs in which a frame or internal slot has 2 choices or fewer |
|---|---|---|---|---|
| All parts equally likely | 24 | 3.4 | 2.3 | 99% |
| 40/35/25, `balance_slots = false` | 15 | 4.1 | 4.0 | 75% |
| 40/35/25, `balance_slots = true` | 15 | 4.2 | 4.0 | 11% |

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
| Arena record, Loghunt, OS Tuning | Kept | Cleared, without a refund |
| OST chips | Kept | 0 |
| COAM | Kept | Kept |
| Archive data, paint, emblems, AC designs | Kept | Kept |

### Pause button

`pause_button` decides what the button does during missions and arena fights:

| Value | The button |
|---|---|
| `nothing` (default) | Does nothing, apart from the game's sound. There is no way to pause |
| `photo_mode` | Opens photo mode, which confirm closes |
| `pause_menu` | Opens the pause menu, as in the unmodded game |

Illegal Entry always has its pause menu. The pause menu itself is never changed.

### Locked menus

With `lock_menus = true`, the shop, training and mission replay stay locked, and their entries are hidden. The game still
announces them with its voice messages and popups.

With `false`, they open as in the unmodded game. A mission that is replayed then counts like any other: winning it gives
parts, and failing it is a death.

### What the mod leaves alone

- The AC that mission 4200 lends the player. Only the loadout of Illegal Entry is changed.
- The save file. There are no snapshots of it, and resets use the game's own functions.

## Settings

| Section | Setting | Default | Meaning |
|---|---|---|---|
| `[gameplay]` | `pause_button` | `nothing` | `nothing`, `photo_mode` or `pause_menu`, see [Pause button](#pause-button) |
| | `lock_menus` | `true` | Keeps the shop, training and mission replay locked |
| | `wipe_ng_plus_progress` | `false` | A death is a full wipe, see [Death](#death) |
| `[rewards]` | `parts_per_mission` | 1 | Any whole number. 0 gives none |
| | `parts_per_chest` | 1 | The same. With 0, these chests are empty |
| | `parts_per_loghunt_reward` | 1 | The same |
| | `parts_per_arena_reward` | 1 | The same |
| | `weapon_odds` | 40 | How likely the kind is, compared to the other two. 0 means never |
| | `frame_odds` | 35 | The same |
| | `internal_odds` | 25 | The same |
| | `balance_slots` | `true` | Favors the slots with the fewest owned parts |
| `[debug]` | `keys` | `false` | Turns on the keys below |
| | `record` | `false` | Writes a detailed log, and saves the game's code and scripts next to it |

A value that makes no sense is reported in the log, and the default is used instead. So are odds that are all 0.

| Debug key | Does |
|---|---|
| F1 | Gives a random part |
| F2 | Wins the current mission |
| F3 | Makes enemies and allies die in one hit, or stops that |
| F4 | Resets the parts in the garage, as an ending does |
| F9 | Adds a marker to the log |

## Status

Everything up to 0.16.1 is built and tried in the game.

| Feature | Since | Tried in the game |
|---|---|---|
| Random parts for missions, free parts blocked | 0.9.0 | Over a whole playthrough. Parts of DLCs are blocked since 0.14.2 |
| Number of parts, odds, `balance_slots` | 0.10.0 | Yes |
| Random parts from chests and Loghunt | 0.11.1 | With 0 to 8 parts |
| Arena rewards | 0.12.0 | Only Freud of the five opponents |
| JAILBREAK start, random starting weapon | 0.12.1 | Yes |
| Locked menus | 0.13.0 | Yes |
| Reset after an ending | 0.14.0 | Yes |
| Death in a mission and in the arena | 0.15.0 | Yes, also failing without being destroyed. No results or COAM since 0.16.1 |
| Photo mode on the pause button | 0.15.1 | Yes |
| Full wipe | 0.16.1 | Yes, but the player had no OST chips left to take |
| VE-60SNA at random, and before the Ice Worm | 0.16.1 | Yes, in NG+ |

**Shelved:** random parts for the first win against every arena opponent (`parts_per_arena_win`).

**Dropped:** skipping the voice messages and popups about locked menus, and renaming or hiding options of the pause menu.

## Next version: 0.17.0

The first version meant for players. Planned, not built yet:

| | 0.16.1 | 0.17.0 |
|---|---|---|
| Pause button | `block_pause_menu`, `true` or `false`. `true` opens photo mode | `pause_button`, with three values. `nothing` is new and the default |
| `lock_menus` | Under `[debug]` | Under `[gameplay]` |
| Debug keys | On by default. F9 always works | All off by default |
| Recording | On by default, with a setting for each kind of file | One setting, `record`, off by default |
| `[diagnostics]` | Holds technical settings, such as waiting times | Gone. Its defaults are built in, and popups are always on |
| Log | Everything | Without `record`: versions, settings, rewards, resets, warnings and errors |
| Other game versions | No warning | The log warns that the version is not tested. What cannot be found with certainty stays off |
| README | For testers | For players |

Settings from an older `.ini` that no longer exist are reported in the log and ignored.

If 0.17.0 passes its tests, it becomes 1.0.0.

## Open questions

- Do the arena rewards of NIGHTFALL, STEEL HAZE ORTUS, HAL 826 and Ayre work like Freud's?
- Does a full wipe take OST chips that were not spent?
- Does a Loghunt rank reached in a failed mission still count? If so, without a full wipe, its parts would be given in the
  garage after the reset.
- Does the game remove C3 parts from players without the DLC?
- Do replayed missions give parts and count as deaths, as described for `lock_menus = false`? The code does not treat them
  differently, but that has not been tested on purpose.
