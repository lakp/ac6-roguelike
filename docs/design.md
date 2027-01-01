# Design

Target: App Ver. 90, Regulation Ver. 1.09.1.

- [Rules](#rules): what the player experiences
- [Settings](#settings)
- [Status](#status): what is built, and what comes next
- [How it works](#how-it-works), feature by feature
- [What is known about the game](#what-is-known-about-the-game)
- [Open questions](#open-questions)

Addresses such as +0xb159b0 are offsets from the start of the game's module. Rows such as 9001 are rows of `MissionParam`.
**(0.16.1)** marks what was built in 0.16.1 and has not been tried in the game yet.

## Rules

### A run

1. **Start.** A new game starts with the JAILBREAK frame instead of FINDER EYE / ORBITER / TOOL ARM / CRAWLER.
2. **First garage visit.** After Illegal Entry the player has the starter kit and one random weapon, and nothing else.
   The starter kit is the JAILBREAK frame, BST-G1/P10, FCS-G1/P01 and AG-J-098 JOSO. Illegal Entry gives no reward.
3. **Every other mission won** gives random parts the player does not own.
4. **An ending** resets the parts to the starter kit and one random weapon. Everything else is kept.
5. **A death** does the same, and the story starts again in the garage after Illegal Entry.

### Where parts come from

| Source | Random parts | Popup |
|---|---|---|
| Story mission won, except Illegal Entry | `parts_per_mission` | Large, as soon as the garage's menu can be used |
| Chest that holds a part | `parts_per_chest` | Small as it opens, large on the results screen |
| Loghunt reward that is a part | `parts_per_loghunt_reward` | Large, on the results screen |
| Arena opponent that gives a part in the unmodded game, first win only | `parts_per_arena_reward` | Large, on the results screen |
| Start of a run | One weapon | Large, in the garage |

- Chests that hold anything else are untouched, and other arena wins give no part.
- **The game itself gives no parts.** ALBA, MELANDER C3, VE-60SNA **(0.16.1)** and every other part that is free in the
  story, for training or with a DLC only come from the sources above. C3 is in the pool whether or not the player owns the
  DLC. The function that gives these parts is blocked; nothing is taken away again afterwards.
- **The left and right versions** of a weapon are separate parts.
- **The random starting weapon** is anything but a shield. EULE/60D counts as a weapon. VE-60LCA is left out, because the
  starter kit cannot power it.

### VE-60SNA before the Ice Worm (0.16.1)

VE-60SNA, left and right, is a random part like any other. The mission Destroy the Ice Worm needs one, so:

- If that mission is next and the player owns neither version, the first part of the reward for the mission before it is
  VE-60SNA, left or right at random. Any further parts of that reward are random as usual.
- This holds in every playthrough. The unmodded game's own gift is not used, as it only comes in the first one.
- If no mission reward is due, with `parts_per_mission = 0` or after quitting before the garage, the player gets it anyway.

### Death

A death is any mission failure, whether or not the AC was destroyed, or an arena loss.

- No failure menu, no results screen and no COAM **(0.16.1)**: the player returns to the garage at once.
- Failing Illegal Entry is not a death. The game's own menu opens.
- Restarting or quitting a mission or a fight costs nothing. It is only possible with `block_pause_menu = false`.
- Forcing the game to close is ignored: no death is written to a file.

| `wipe_ng_plus_progress` | `false` (default) | `true` |
|---|---|---|
| Parts | Reset | Reset |
| Story | Start of the current playthrough | Start of the first playthrough |
| Playthrough count, endings seen | Kept | Cleared |
| Chests that hold parts | Stay open, as in the game's own next playthrough | Closed again |
| Arena record, Loghunt, OS Tuning | Kept | Cleared, without a refund **(0.16.1)** |
| OST chips | Kept | 0 **(0.16.1)** |
| COAM | Kept | Kept: with the shop locked, there is nothing to spend it on |
| Archive data and its pickups, paint, emblems, AC designs | Kept | Kept |

### Menus

- **Never unlocked:** shop, training and mission replay. Their entries are hidden. The game still announces them.
- **The pause button** opens photo mode instead of the pause menu during missions and arena fights, except in Illegal
  Entry. The pause menu itself is not changed.

### Left alone

- Only the starting mission's loadout is edited. Mission 4200 also puts the player in an AC of its own; that one and its
  hidden parts stay as they are.
- No save snapshots. Resets use the game's own functions.

## Settings

| Section | Setting | Default | Meaning |
|---|---|---|---|
| `[gameplay]` | `block_pause_menu` | `true` | Photo mode instead of the pause menu |
| | `wipe_ng_plus_progress` | `false` | A death is a full wipe, see the table above |
| `[rewards]` | `parts_per_mission` | 1 | Any whole number, without an upper limit; 0 gives none |
| | `parts_per_chest` | 1 | The same; 0 leaves these chests empty |
| | `parts_per_loghunt_reward` | 1 | The same |
| | `parts_per_arena_reward` | 1 | The same |
| | `weapon_odds`, `frame_odds`, `internal_odds` | 40, 35, 25 | How likely each kind is, compared to the others; 0 means never |
| | `balance_slots` | `true` | Favor the slots the player owns the fewest parts for |
| `[debug]` | `keys` | `true` | F1 to F4, see below |
| | `lock_menus` | `true` | Off for testing, because replays save much time |

`[diagnostics]` holds the settings of the testing build, which `dist/ac6-roguelike.ini` explains.

A negative number or text is reported in the log, and the default is used. So are odds that are all 0, because
`parts_per_mission = 0` already turns rewards off.

**Debug keys:** F1 awards a random part, F2 wins the current mission, F3 makes enemies die in one hit, F4 resets the parts,
F9 adds a marker to the log.

## Status

| Feature | Built in | Tried in the game |
|---|---|---|
| Random part after each mission, fixed parts blocked | 0.9.0 | Yes, over a whole playthrough |
| Number of parts, odds, `balance_slots` | 0.10.0 | Yes |
| Random parts from chests and Loghunt | 0.11.0, 0.11.1 | Yes, with 0 to 8 parts |
| Arena rewards, JAILBREAK start, random starting weapon | 0.12.0, 0.12.1 | Yes, but only Freud of the five opponents |
| Menu locks | 0.13.0 | Yes |
| Parts reset after an ending, F4 | 0.14.0 | Yes |
| Death in a mission | 0.14.1 | Yes, when destroyed; not yet when failing in another way |
| Parts of DLCs blocked | 0.14.2 | Yes |
| Pause menu blocked, death in the arena | 0.15.0 | Yes |
| Photo mode on the pause button | 0.15.1 | Yes |
| Full wipe: playthrough count, chests, progress flags | 0.16.0 | Yes |
| No results or COAM after a death, rest of the full wipe, VE-60SNA at random | 0.16.1 | Not yet |

Shelved: random parts for every first arena win (`parts_per_arena_win`).
Dropped: skipping the voice messages and popups about the shop and training, renaming or hiding options of the pause menu.

## How it works

### Drawing a part

1. Draw the kind by the odds. Kinds with odds of 0, or of which the player owns everything, are left out.
2. With `balance_slots`, keep only the slots of that kind for which the player owns the fewest parts and has some left to
   get, and pick one of them at random. Weapons have four slots (each arm, each side of the back), frames four (head,
   core, arms, legs) and internals three (generator, booster, FCS).
3. Draw one of the parts left that the player does not own. All are equally likely.

Each part of a reward counts as owned when the next one is drawn. Rewards stop when the player owns every part they can
get, which also bounds a huge number. The inventory says what the player owns, so there is nothing extra to save. The
starting weapon is always a weapon and ignores the odds.

The pool has 314 parts: 194 weapons, 84 frame parts and 36 internals.

**Why odds and balancing.** A playthrough has about 37 missions. With every part equally likely, one recorded playthrough
gave 25 weapons, 8 frame parts and 3 internals. Simulated for 36 rewards of one part each, with the starter kit included
in the choices per slot at the end:

| | Weapons in total | Per frame slot | Per internal slot | Runs in which a frame or internal slot has 2 or fewer |
|---|---|---|---|---|
| All parts equally likely | 24 | 3.4 | 2.3 | 99% |
| 40/35/25, `balance_slots = false` | 15 | 4.1 | 4.0 | 75% |
| 40/35/25, `balance_slots = true` | 15 | 4.2 | 4.0 | 11% |

### Mission rewards

- A win is counted when flag +5403 comes on in a story mission (see [mission flags](#missions-and-their-flags)).
- The parts are added all at once when the window `01_GarageTopMenu` opens, on the game's thread. Their popups follow one
  after another. Those not seen before a sortie wait for the next visit.
- The popup is the game's own menu step, created with the same parent as the garage's menu.

### Parts the game gives for free

- **In the story and for training:** command 1:250 of the garage's state machine, through +0xaf40d0. State machines reach
  the handler for their commands (+0x179f7d0) through a table, and the mod replaces that entry. This changes no code.
- **With a DLC:** +0xd4c710 gives the parts of each DLC the player owns, on any visit to the garage and without a command.
  So the mod also hooks +0xaf40d0 itself.

Both use the same rule: no parts, anything else is allowed. Up to 0.16.0, VE-60SNA was let through.

### VE-60SNA before the Ice Worm (0.16.1)

The garage's state machine turns flag 3466 on when Destroy the Ice Worm (row 3230, flag 3430 once won) becomes the next
mission. This is the script, in the recorded machine `t001000000`, group 0x7ffffff4:

| State | Does |
|---|---|
| 12 | If 3466 is off and enough of the missions before are won, goes to 13 |
| 13 | In the first playthrough, leads to 15. Later (`f322() > 1`), goes straight to 14 |
| 15 | Gives VE-60SNA (R), command 1:250. Goes to 14 |
| 14 | Turns 3466 on |

So by the script the flag comes on in every playthrough, and only the gift is skipped. That has not been
recorded in a later playthrough yet. Both happen before the garage's menu opens, and in the one recording with both, the
flag came 3 s before the reward.

Right before handing out a reward, the mod checks: 3466 on, 3430 off, and neither 30270000 (R) nor 35270000 (L) in the
inventory. If so, the first part is one of the two at random, whatever the odds say. The game's gift in state 15 is blocked
like every other. This replaces the gift that the mod has made in later playthroughs since 0.14.0.

### Chests

+0xa4c290 `(MapItemMan*, const Lot*, ...)` hands out what a chest holds. `Lot` is a count and up to six entries of 12 bytes,
item first. The hook passes on a copy in which random parts take the place of the original part, so the game adds them
itself and both of its popups name them.

- With 0, the part is left out of the copy: nothing is added or shown.
- A lot and the game's list of popups hold six entries. The mod adds any further parts itself, with popups in the garage.
- After a mission without a results screen (flag +5424 never comes on), the mod shows the large popup in the garage.
- Filtering later, at +0xa4add0, does not work: the game has already noted the original for its popup.

### Loghunt and arena rewards

The routine at +0x436480 `Items* (Lineup*, Items* out)` goes through all rewards whose condition is met. For each that
+0x438540 reports as missing (1), it calls +0xd2ecb0 and adds the item to `out`. The results screen then makes a large popup
for every item in that list, with +0x10158d0.

- **Parts:** while the routine runs, the hook on +0x438540 answers "locked" for each part and notes it. Afterwards the mod
  gives the random parts and adds them to `out`, making room with the game's own function (+0x438fc0).
- **Once each:** +0x438540 looks for the part in the inventory, where a replaced one never is. The mod goes by a flag
  instead, which the garage's state machine turns on after the rank is reached or the opponent beaten. The flag is part of
  the save, and NG+ keeps it. Already owning the part does not cost the reward.
- **Conditions:** `EquipmentLineupParam` has the part at +0x0 and its condition at +0x10, a row of `UnlockParam_Equipment`.
  Type 4 is a Loghunt rank, type 3 an arena opponent (row of `ArenaParam`). Parts with any other condition still go by the
  inventory, and are replaced once per session.
- **Several parts for one reward** count once: Ayre gives two.
- **No results screen:** some missions go straight to the garage (5010 for one). If a flag comes on there without its
  reward, the parts are given in the garage, with popups there.

Loghunt ranks 1 to 15 have flags 6401 to 6415 and give one part each. The arena rewards are:

| Opponent | Flag | Part in the unmodded game |
|---|---|---|
| 128 Freud | 6447 | Vvc-700LD (L) |
| 208 NIGHTFALL | 6448 | HC-2000/BC SHADE EYE |
| 209 STEEL HAZE ORTUS | 6449 | EL-PW-01 TRUENO (R) |
| 210 HAL 826 | 6450 | IB-C03W1: WLT 011 (R) |
| 211 Ayre | 6451 | IA-C01W6: NB-REDSHIFT (R), IA-C01W7: ML-REDSHIFT |

### The start of a new game

The game's reset routine, +0x47e840 `(int mode, PlayerGameData*, int row)`, takes the start from a row of `CharaInitParam`.
The row has a column for each part, and one for a stored AC design (+0xa8). If that is not -1, the design counts and the
columns do not. `MissionParam` +0x11c can lend the player an AC for one mission: 2010 (Illegal Entry) lends row 30000020, the
same that a new game starts from, and 4200 lends 30000000. Apart from training, no other mission does.

1. A hook on the routine edits the row just before it is read: no design, and the start kit in the columns, with the
   weapons of the unmodded game. Mission 2010 no longer lends an AC, so the player uses their own.
2. The routine first runs about 6 s after launch, before the title screen, so this hook goes in as soon as the game's
   window is there. The others follow after `startup_delay_ms`.
3. When the garage's menu opens after the first mission, the parts are reset as below. That is due when mission 2010 was
   won for the first time, or flag 3400 came on, both only in the first playthrough. After quitting in between, it is due
   if the player owns exactly the start kit.

### Resetting the parts

The first visit to the garage, an ending, a death and F4 all do the same, in three steps with half a second between them,
on the game's thread and in the garage:

1. Add what is missing of the starter kit, without popups.
2. Put the kit on the AC with the game's function for that (+0x46e9f0), and empty the weapon slots.
3. Remove every other part (+0x475150), and give a random weapon with the large popup.

**Safeguards.** Nothing is removed if one of the functions was not found with certainty, or if the AC's frame is not where
it must be. A part that is still on the AC stays. So do hidden weapons and everything that is not a part.

**Slots.** Head, core, arms and legs are 0x12 to 0x15. Booster, generator and FCS are where the AC has one now. Only tanks
have no booster; the game numbers the three one after another, so its slot is the one before the generator's.

**Noticing an ending.** The playthrough count goes up by one while the won mission is still the current one, or a moment
later. Loading a save sets it as well, but only from the title screen, where it is 0. So it counts as an ending if a won
story mission was running less than 3 s before.

**Quitting halfway** is ignored. The garage's menu opens about 15 s after the ending, and the parts are reset then. If the
game is closed before that, they stay.

### Death

**Noticing it.**

| Where | Sign |
|---|---|
| Mission | Command 1:225 with 1 as its first value, which opens the failure menu. All 37 recorded mission machines that have it share it. It does not depend on how the mission was failed |
| Arena | +0xdc1e40, which makes the failure menu, is called with 1 in an arena row |

**Starting the story again.** In place of the menu, the mod calls +0xb159b0, which the game uses after an ending (command
1:254), at the same point and on the game's thread. It clears the flags of the story, menus and missions, raises the
playthrough count and goes to the garage. The mod finds it, and the object at `CSEventMan` +0x90 that it works on, through
the command handler's code.

- **The playthrough count** is put back, or set to 0 for a full wipe, 0.3 s after the player arrives in the garage. The
  garage's state machine, which reads it, starts about 0.5 s later. The parts are reset when the garage's menu opens.
- **In the arena,** the failure menu's step has to wait, as if it was still at work, until the row changes. Then it ends
  without having opened. If the row has not changed after 8 s, the menu opens after all, as the way out.
- **If the story did not start again** by the time the garage's menu opens, as the old playthrough count shows, the mod
  calls the function once more from there.

**No results screen (0.16.1).** The object goes through these states: 1 shows the results (`02_MissionResult`), 3 starts
the story again, 0 is idle. COAM is added about 0.9 s after that window opens, by the window itself.

- After an arena loss, the window never opens and no COAM is added, and the story still starts again.
- In a mission it does open. The mod refuses it during a death, as it refuses the failure menu: the step ends at
  once with the status for "closed". Wins and endings keep their results.
- The game's own way to lose a mission (+0xb057c0 to row 9001) only leads to the garage. It cannot start the story again,
  so it is not used.
- If the player is still in the mission after 8 s, the mod calls +0xb159b0 once more and lets the results open, as the way out.
- Not tried yet: that the object goes on to state 3 when the window was refused.

### The full wipe

Runs on arrival in the garage, when the playthrough count is set.

| What | How |
|---|---|
| Playthrough count | `GameDataMan` +0x170 is set to 0 |
| Endings seen | Flags 6000 to 6002 are turned off |
| Arena ranks, Loghunt ranks, arena rewards | Flags 6050 to 6056, 6401 to 6415 and 6447 to 6451 are turned off |
| Chests | The flags of `ItemLotParam` rows whose item is a part are turned off **(0.16.1)**. 0.16.0 turned off those of archive pickups too |
| Arena record **(0.16.1)** | +0x4464b0 on the object at `GameDataMan` +0x58 |
| Loghunt count and rank **(0.16.1)** | +0x1198300 on the object at `GameDataMan` +0x68 |
| OS Tuning **(0.16.1)** | +0x4420e0 on the object at `GameDataMan` +0x70 |
| OST chips **(0.16.1)** | `PlayerGameData` +0x138 is set to 0 |

- **Chest flags** are at row +0x4c (one for each of eight items) and +0x6c (for all). Those of parts are 4444, 4445, 4447,
  4450, 4460, 4470 to 4479, 4481 to 4483, 4485 to 4487, 2102403010, 2102403020, 2102403030, 2102403040 and 2102403200.
- **The three clearing functions** are the game's own. It calls them for a new game, in +0x47d900, where the mod can read
  their addresses. Calling +0x47d900 whole could also clear paint, emblems or AC designs. They rebuild lists, so they have to
  run on the game's thread. The loading screen's windows already run at that time.
- **Flags that come back:** in 0.16.0 the garage turned the flags for ranks and arena rewards on again, as the records were
  still there. With the records cleared, they should stay off. If not, the mod gives no reward for them.

### Menu locks

Each entry of the garage's menus has a row in `UnlockParam_MenuCommand` with the flag that unlocks it. The mod points these
rows, in memory, at flag 3198. No recorded script mentions that flag, and it was off in every recorded session.

| Menu | Rows | Flag in the unmodded game |
|---|---|---|
| Shop: enter, buy, sell, try on | 10050 to 10053 | 3127 |
| Training | 10100 | 3123, the same as for Assembly, from the first garage visit |
| Replay missions | 10072 | 3134, from the first garage visit |

The save is not touched: the original flags still come on as usual. That way existing saves are locked too, NG+ stays
locked, and removing the mod brings the menus back.

### Pause menu and photo mode

- The pause menu and the failure menu share the window `01_MainMenu`, but only the failure menu is made by +0xdc1e40. So the
  mod refuses a window of this name unless that function was called just before.
- Each time it refuses one, it sets the flag at `CSPhotoModeMan` +0x418. The game looks at it once per frame (+0xa54230),
  asks +0xa54dc0 whether photo mode can open, and opens it with +0xa53da0. Both offsets are read from that code.
- If photo mode is not open after 150 ms, the mod asks again, up to 600 ms after the button. Then it gives up and clears
  the flag. Confirm closes photo mode, so the pause button works again at once.

## What is known about the game

### Setup

- **`disable_arxan = true` is needed** in the `.me3` file. Otherwise the game's copy protection, Arxan, puts hooked
  functions back: in one session five at once, 231 s in. With it, no hook was undone in a whole playthrough.
- **CPU breakpoints** crash the game as a save loads, so they cannot be used for tracing.

### Objects and rows

| Place | Meaning |
|---|---|
| `CSEventState` +0x24 | Current row: below 9000 a story mission (2010 is Illegal Entry), 9001 the garage, 92xx training, 94xx the arena, -1 the title |
| `GameDataMan` +0x8 | `PlayerGameData` |
| `GameDataMan` +0x40 | Marks of the shop's and rewards' lineup. Not the Loghunt |
| `GameDataMan` +0x48 | State of an arena fight |
| `GameDataMan` +0x58, +0x68, +0x70 | Arena record, Loghunt, OS Tuning |
| `GameDataMan` +0x108 | On during loading. Not a death counter, as the published table has it |
| `GameDataMan` +0x170 | Count of playthroughs, from 0 |
| `PlayerGameData` +0x10 | AP |
| `PlayerGameData` +0x74, +0x78 | COAM, and all COAM earned |
| `PlayerGameData` +0x138 | OST chips |
| `PlayerGameData` +0x670 | Last used index of the inventory. Slots before it can be empty, so the item count is not its length |

`NpcParam` hit points decide the AP of ordinary enemies, but not of enemy ACs.

### Flags

| Flag | Meaning |
|---|---|
| 2050 | On during an arena fight |
| 3200 | On while the garage loads |
| 3400 to 3435 | Missions cleared. 3400 is Illegal Entry, 3430 Destroy the Ice Worm |
| 3466 | Destroy the Ice Worm is next |
| 5011 | In the garage. Comes on up to 0.2 s after the menu opens |
| 5051 | Counts as a win in every mission. The garage turns it off |
| 5084 | On while a sortie loads |

A story restart leaves these on besides the ones listed for the full wipe: 2040, 6200 to 6260, 6462, 65xx and 66xx. What
they are for is not known.

### Missions and their flags

A mission's own flags start at 2,100,000,000 + 10,000 x its `mstID`. The last four digits are the script event that sets the
flag, and events 5400 to 5499 are shared by all missions.

| Flag | Script name | When |
|---|---|---|
| +5401 | Accepted state complete | The player gets control |
| +5402 | In-mission state complete | The objective is met, or the AC is destroyed |
| +5403, +5404 | Result processing: success, debriefing complete | 0 to 28 s later |
| +5405 | Success ending complete | 8 s after that. The payout follows 2 to 3 s later |
| +5424 | | The results screen opens. Some missions skip it |
| +5414, +5425, +5415 | | Destroyed: at once, the failure screen 5 s later, and its end 2 s after that |

- Abandoning a mission sets none of them, and arena fights use none.
- **These flags only report.** Setting them by hand does nothing. A state machine (ESD) starts the events of the script and
  waits for them to end. Editing the script does not win a mission either.
- **State machines are in `EsdRepository`**, a hash table by name: bucket count at +0x94, buckets at +0x98. A mission's name
  is `t01` and the digits of its map, so Attack the Watchpoint (`m01_02_60_00`) is `t010260000`. The garage is `t001000000`.
- **Every mission shares the machines at the top.** Machine 0x7ffffffa decides the outcome. It is a win if the mission's own
  machine 7002 returns 10 or flag 5051 is on, and a failure if that returns 11 or the player's AC is destroyed.
- **After a win, the mission's own ending runs** (machine 7021). It can wait for events that only a normal win leads to, and
  so can 7004 and 7005. F2 skips these waits.
- **A command** has in its table of functions its number at +0x10, its count of values at +0x18 and a value by index at
  +0x20.

### How parts reach the inventory

| Source | Path |
|---|---|
| Shop | +0xd30840, which gets the function to use as its third argument, here `AddItem` (+0xd30670) |
| Loghunt and arena reward | +0xd30840 with a twin of `AddItem` (+0xd30730), from +0x436480 |
| Chests | +0xa4add0, at the moment the chest is opened |
| Fixed points in the story, and DLCs | +0xd30840 with `AddItem`, from +0xaf40d0 |

All lead to +0x474d80 for items not held yet, which also fills the inventories of enemy ACs. The inventory holds two hidden
weapons, 299100 and 299300, from the start.

### Windows and popups

- While a window is open, +0xd61af0 runs its step once per frame, and opens the window in the first one. The step has the
  window's name at +0x60, its parent at +0x50 and the window at +0x130. If there is no window after that, the step ends
  with status 3, as if it had been closed.
- A parent is another kind of object than a window: using a window as one crashes the game.
- The add-item functions show no popup. A chest adds its part to a list in `MapItemMan` (+0x80, count at +0xd0, six at
  most) with +0xa4f140, and the Loghunt routine returns a list.
- The pause menu is asked for by +0xd83d70, which runs once per frame, when the number at +0xd0 of the object at
  +0x4e15530 is 7.

## Open questions

- Does flag 3466 come on in a later playthrough, as the script says?
- Does a mission failed without being destroyed go through command 1:225 as well? Expected, not seen yet.
- Does the game go on to the garage when `02_MissionResult` is refused?
- Does a Loghunt rank reached in a failed mission still count? If so, with `wipe_ng_plus_progress = false` its parts would
  be given in the garage, after the reset.
- Do the arena rewards of NIGHTFALL, STEEL HAZE ORTUS, HAL 826 and Ayre work like Freud's?
- Does the game remove C3 parts from players without the DLC?
