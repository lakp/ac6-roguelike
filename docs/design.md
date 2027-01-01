# Design

Target: App Ver. 90, Regulation Ver. 1.09.1.

## Rules

- **Start** (built in 0.12.0)**:** the FINDER EYE / ORBITER / TOOL ARM / CRAWLER starter frame is replaced with JAILBREAK.
- **First garage visit** (built in 0.12.0)**:** the player has the starter kit (JAILBREAK frame, BST-G1/P10, FCS-G1/P01,
  AG-J-098 JOSO) and one random weapon, and nothing else. Illegal Entry gives no reward of its own.
- **Mission cleared** (built in 0.9.0)**:** for every mission but Illegal Entry, random parts the player does not own, one by default, announced in the garage with the game's large popup.
- **Arena wins** give no part, except for the five opponents that give one in the unmodded game. Those give random parts,
  as many as the ini says, once each.
- **Never unlocked** (built in 0.13.0)**:** shop, training, mission replay.
- **Loghunt rewards and chests that contain parts:** replaced with random parts, as many as the ini says. 0 gives none.
  Chests holding anything else are untouched.
- **No free parts at fixed points** (built in 0.9.0)**.** ALBA, MELANDER C3 and every other part the game gives in the
  story or for training only come from random drops, C3 whether or not the player owns the DLC. JAILBREAK is the start kit.
  The command that gives them is blocked. Parts are not taken away again afterwards.
- **Only the starting mission's loadout is edited.** Another mission (row 4200) puts the player in an AC of its own. It
  stays as it is, and so do its hidden parts.
- **VE-60SNA, left and right:** never drawn at random. The game grants them as usual. After a reset the mod gives the
  right one where the game would have, see below.
- **Left and right versions** of a weapon are separate parts.
- **Random starting weapon:** anything but a shield. EULE/60D counts as a weapon. A weapon the starter
  kit cannot power is redrawn (VE-60LCA on the numbers seen so far).
- **Ending** (built in 0.14.0)**:** parts reset to the starter kit plus a random weapon. Everything else is kept.
- **Death:** any mission failure or arena loss. Quitting or restarting a mission or an arena fight is not one. Forcing
  the game to close is ignored: no death is written to a file.
  There is no failure menu: the player returns to the garage at once. Parts reset as above, and the story restarts
  in the garage after Illegal Entry, where the game's own next playthrough starts too:

  | `wipe_ng_plus_progress` | `false` (default) | `true` |
  |---|---|---|
  | Story | Start of the current playthrough | Start of the first playthrough |
  | Playthrough count | Kept | Wiped |
  | Loghunt, arena, OST chips, OS tuning | Kept | Wiped |
  | COAM | Kept | Kept: with the shop locked, there is nothing to spend it on |
  | Chests | Stay open, as in the game's own next playthrough | Closed again |

- **Pause menu** (built in 0.15.0)**:** does not open during missions and arena fights, unless `block_pause_menu` is off. It
  is on by default. Since 0.15.1, photo mode opens in its place, if the game allows it at that moment. In Illegal Entry, where nothing is at stake, the menu opens. The menu itself stays as it is.
- **Debug keys:** F1 awards a random part; F2 completes the current mission; F3 makes enemies weak; F4 resets the parts.

Assumed, not confirmed: failing the opening mission restarts it.

## Approach

| Feature | Approach |
|---|---|
| Menu locks | Point rows of `UnlockParam_MenuCommand` at a flag that is never set, see below |
| Starter frame | Edit the row of `CharaInitParam` for a new game in memory, and lend no AC in mission 2010 |
| Starting weapon | Empty the weapon slots, remove the weapons and add a random one with the game's own functions, in the garage |
| Fixed parts | Filter command 1:250 of the state machines, for all parts but VE-60SNA |
| Mission reward | Count wins by flag +5403 in story missions, and give the parts in the garage |
| Chests, Loghunt | A filter on the game's part grants: allow, replace or block |
| Resets | The game's own functions, not save snapshots. A small marker file finishes a reset interrupted by quitting |

## Number and kind of parts (built in 0.10.0)

A playthrough has about 37 missions, and 192 of the 312 parts in the pool are weapons, 84 frame parts and 36 internals.
With every part equally likely, one recorded playthrough gave 25 weapons, 8 frame parts and 3 internals.

```ini
[rewards]
; Parts for each mission cleared. Any whole number; 0 gives none. Each part has a popup of its own.
parts_per_mission = 1
; How likely each kind of part is, compared to the others. Any whole numbers; 0 means never.
weapon_odds = 40
frame_odds = 35
internal_odds = 25
; Favor the slots you own the fewest parts for, so that no slot falls behind.
; Set to false to make every part of a kind equally likely.
balance_slots = true
```

**Number of parts.** There is no upper limit. Rewards stop when the player owns every part they can get, which also
bounds a huge number. All parts of a reward are added at once, on arrival in the garage. Their popups follow one after
another, and those not seen before a sortie wait for the next visit.

**Drawing a part.**

1. Draw the kind by the odds. Kinds with odds of 0, or of which the player owns everything, are left out.
2. With `balance_slots`, keep only the slots of that kind for which the player owns the fewest parts and has some left to
   get, and pick one of them at random. Weapons have four slots (each arm, each side of the back), frames four (head,
   core, arms, legs) and internals three (generator, booster, FCS).
3. Draw one of the parts left that the player does not own. All are equally likely.

Each part of a reward counts as owned when the next one is drawn. The inventory says what the player owns, so there is
nothing extra to save.

**Settings that make no sense.** A negative number or text is reported in the log, and the default is used. So are odds
that are all 0, because `parts_per_mission = 0` already turns rewards off.

**Where it applies.** F1 gives one part, and chests and Loghunt rewards will give as many as set below, all drawn the same
way. The random starting weapon is always a weapon and ignores these settings.

Simulated for 36 rewards of one part each. The choices per slot at the end include the starter kit:

| | Weapons in total | Per frame slot | Per internal slot | Runs in which a frame or internal slot has 2 or fewer |
|---|---|---|---|---|
| Before | 24 | 3.4 | 2.3 | 99% |
| 40/35/25, `balance_slots = false` | 15 | 4.1 | 4.0 | 75% |
| 40/35/25, `balance_slots = true` | 15 | 4.2 | 4.0 | 11% |

## Chests and Loghunt rewards (built in 0.11.0)

```ini
; Random parts for each chest that holds a part. Any whole number; 0 leaves these chests empty.
parts_per_chest = 1
; Random parts for each Loghunt reward that is a part. Any whole number; 0 gives none.
parts_per_loghunt_reward = 1
```

Both go under `[rewards]` and use the same odds and balancing as missions.

| | Parts arrive | Popup |
|---|---|---|
| Chest | As the chest opens | The game's own: small as it opens, large on the results screen |
| Loghunt | During the results | The game's own: large, on the results screen |

**Chests.** +0xa4c290 `(MapItemMan*, const Lot*, ...)` hands out what a chest holds. `Lot` is a count and up to six
entries of 12 bytes, item first. The hook passes on a copy in which random parts take the place of the original part, so
the game adds them itself and both of its popups name them. Anything that is not a part stays as it is, as would VE-60SNA.

- With 0, the part is left out of the copy: nothing is added or shown.
- A lot and the game's list of popups hold six entries. The mod adds any further parts itself, with popups in the garage.
- A mission that skips the results screen (flag +5424 never comes on) shows no large popup. The mod then shows it in the
  garage.
- Filtering later, at +0xa4add0, does not work: the game has already noted the original for its popup.

**Loghunt rewards (changed in 0.11.1).** The routine at +0x436480 `Items* (Loghunt*, Items* out)` goes through all rewards
whose condition is met. For each that +0x438540 reports as missing (1), it calls +0xd2ecb0 and adds the item to `out`. The
results screen then makes a large popup for every item in that list, with +0x10158d0.

- **Parts:** while the routine runs, the hook on +0x438540 answers "locked" for each part and notes it. After it, the mod
  gives the random parts and adds them to `out`, making room with the game's own function (+0x438fc0).
- **Once per rank:** +0x438540 looks for the part in the inventory, where a replaced one never is. The mod goes by the
  rank's flag instead (6401 to 6415). The garage's state machine turns it on when the player first comes back with that
  rank. It is part of the save, and NG+ keeps it. Owning the part already does not cost the reward.
- **Ranks:** `EquipmentLineupParam` has the part at +0x0 and its reward condition at +0x10, a row of
  `UnlockParam_Equipment`. Type 4 there means "from this rank on". The right and left version of a weapon can both belong
  to a rank; they count as one reward.
- **No results screen:** some missions go straight to the garage (5010 for one). If a rank's flag comes on there without
  its reward, the parts are given in the garage, with popups there.
- Parts with another condition than a rank still go by the inventory, and are replaced once per session.

**Confirmed with 0.11.0 and 0.11.1:** chests give 0, 1 and 8 parts, and Loghunt gives 0, 1 and 3. Loghunt popups show on
the results screen, nothing came twice after a restart, and a player who already owned MIND ALPHA still got the reward for
rank 1. Each of the 15 ranks gives one part; no rank gives both sides of a weapon.

### Arena rewards (built in 0.12.0)

```ini
; Random parts for each arena opponent that gives a part in the unmodded game: Freud, NIGHTFALL,
; STEEL HAZE ORTUS, HAL 826 and Ayre. Once for each. Any whole number; 0 gives none.
parts_per_arena_reward = 1
```

The routine for Loghunt rewards also gives six parts for beating an arena opponent (condition of type 3, with the row of
`ArenaParam`). 0.11.1 treated these like Loghunt rewards without a rank, so they came again after every restart.

| Opponent | Flag | Part |
|---|---|---|
| 128 Freud | 6447 | Vvc-700LD (L) |
| 208 NIGHTFALL | 6448 | HC-2000/BC SHADE EYE |
| 209 STEEL HAZE ORTUS | 6449 | EL-PW-01 TRUENO (R) |
| 210 HAL 826 | 6450 | IB-C03W1: WLT 011 (R) |
| 211 Ayre | 6451 | IA-C01W6: NB-REDSHIFT (R), IA-C01W7: ML-REDSHIFT |

- **Once per opponent:** the garage's state machine turns the flag on when it is off and the opponent has been beaten,
  just like the flags for ranks. The mod goes by it in the same way. Ayre's two parts count as one reward.
- **Popup:** on the results screen after the fight. The routine runs there, about 20 s before the flag comes on in the
  garage.
- **Confirmed with 0.12.0:** Freud gave 1, 0 and 2 parts as set, and nothing in a rematch or after a restart. The other
  four opponents work the same way but were not fought.
- **To check in the game:** that NG+ keeps the flags like those for ranks.

## The start of a new game (built in 0.12.0)

**What the unmodded game does.** Its reset routine, +0x47e840 `(int mode, PlayerGameData*, int row)`, takes the start from a
row of `CharaInitParam`. The row has a column for each part, but also one for a stored AC design (+0xa8). If that is not
-1, the design counts and the columns do not. `MissionParam` +0x11c can lend the player an AC for one mission: 2010
(Illegal Entry) lends row 30000020, the same that a new game starts from, and 4200 lends 30000000. Apart from training, no other
mission does.

**What the mod does.**

1. A hook on the routine edits the row just before it is read: no design, and the start kit in the columns. That is the
   JAILBREAK frame with the weapons and internals of the unmodded game. Mission 2010 no longer lends an AC, so the player
   uses their own. Mission 4200 is not touched.
2. The routine first runs about 6 s after launch, before the title screen, so this hook goes in as soon as the game's
   window is there. The others follow after `startup_delay_ms`.
3. When the garage's menu opens after the first mission, the weapon slots of the AC are emptied with +0x46e9f0, and half
   a second later the weapons are removed with +0x475150. Then a random weapon is added.

**Safeguards.** Nothing is removed if one of the functions was not found with certainty, or if the AC's frame is not
where it must be. A weapon that is still on the AC stays. Hidden weapons are left alone.

**When the swap is due.** Mission 2010 was won for the first time, or flag 3400 came on, both only in the first
playthrough. After quitting in between, it is due if the player owns exactly the start kit.

**Confirmed with 0.12.0** in a new game, from the start to the garage after the second mission: the frame was JAILBREAK,
the three weapons were removed and the game went on as usual. With 0.12.1 the random weapon is the only one after
Illegal Entry, and the next mission gives its reward.

## Menu locks (built in 0.13.0)

Each entry of the garage's menus has a row in `UnlockParam_MenuCommand` with the flag that unlocks it. The mod points these
rows, in memory, at flag 3198. No recorded script mentions that flag, and it was off in every recorded session:

| Menu | Rows | Flag now |
|---|---|---|
| Shop: enter, buy, sell, try on | 10050 to 10053 | 3127 |
| Training | 10100 | 3123, the same as for Assembly, from the first garage visit |
| Replay missions | 10072 | 3134, from the first garage visit |

- The save is not touched: the original flags still come on as usual. That way existing saves are locked too, NG+ stays
  locked, and removing the mod brings the menus back.
- Row 10100 has two published names, "Assemble" and "training unlock". The second fits, because Assembly has rows of its
  own (10000, 10010). To check in the game. If it is wrong, the command that makes the training missions available
  (1:221 with 9200 to 9206) can be blocked like the one for fixed parts.
- `[debug] lock_menus = false` keeps the menus open, because replays make testing much faster.

## Confirmed on 1.09.1

From a new game played through the first six missions, one failure and one abandoned mission:

- All five function patterns match and resolve to one address each.
- Menu locks match the modded file they were first read from, except that shop row 10052 also uses flag 3127.
- **Parts arrive in four ways:**

  | Source | Path |
  |---|---|
  | Shop | +0xd30840, which gets the function to use as its third argument, here `AddItem` (+0xd30670) |
  | Loghunt reward | +0xd30840 with a twin of `AddItem` (+0xd30730), from the reward routine at +0x436480 |
  | Chests | +0xa4add0, at the moment the chest is opened. It does not use +0xd30840 |
  | Fixed points in the story | +0xd30840 with `AddItem`, from +0xaf40d0 |

- **Command 1:250 of the garage's state machine (`t001000000`) gives all fixed parts**, through +0xaf40d0
  `bool (const int* item, bool)`. No other recorded machine has it. It names 25 parts: the C3, 5008xxxx, ALBA (flag
  6523, after row 5040) and JAILBREAK (flag 6522, after row 4200) frames, VE-60SNA (R), and eight for the training
  missions 9200-9205. The machine only shows a popup if the function returns true.
- **The block changes no code.** All commands of bank 1 go to +0x179f7d0, one of two functions that call +0xaf40d0. State
  machines reach it through the second entry of its class's table, and the mod replaces that entry. A command's own
  table has its number at +0x10, its count of values at +0x18 and a value by index at +0x20.
- **Without `disable_arxan = true` the game puts hooked functions back.** Its copy protection, Arxan, checks the code from
  time to time. In one session five hooks went at once, 231 s in, just after the ending. With the setting on, me3
  overwrites the start of each check, and no hook was undone in a whole playthrough, ending included. One place that
  looks like a check stays intact.
- **The garage's menu is the window `01_GarageTopMenu`.** It opens 20 ms after `01_GarageTerminal`, and flag 5011 comes on
  up to 0.2 s later. Fixed parts are given just before both.
- `GameDataMan` +0x170 counts playthroughs. It goes from 0 to 1 just after the ending, and the story flags are cleared.
- Mission rows below 9000 are story missions, 9001 is the garage, 92xx is training and 94xx is the arena.
- **The game shows a popup only for chests and Loghunt rewards, and only after the mission.** The add-item functions show
  none. A chest adds its part to a list in `MapItemMan` (+0x80, count at +0xd0, six at most) with +0xa4f140. The Loghunt
  routine returns a list of what it gave, from which +0x10158d0 makes the popup. A purchase shows nothing.
- The popup is a menu step. While a window is open, +0xd61af0 runs its step once per frame. The step keeps the window at
  +0x130 and the window's parent at +0x50. A parent is another kind of object than a window: using a window as one
  crashes the game.
- That list shows in two ways: a small popup during the mission, and the large one on the results screen. Missions that
  skip that screen, like Attack the Watchpoint, never show the large one.
- Menus are chains of steps. +0xd428b0 calls the stored function that creates the next one.
- All of them lead to +0x474d80, for items not held yet. It also fills the inventories of enemy ACs.
- **The game has a routine that resets the player to a new game** (+0x47e840). It gives the starting loadout, and runs at
  startup, when entering a save from the title, and on return to the title. A candidate for the resets.
- Inventory slots can be empty in the middle, so the item count is not the length of the list. The last used index is
  at `PlayerGameData` +0x670.
- The C3 set arrives on the first garage visit, with flag 3400.
- **The DLC's parts have a second way in, which the block does not cover.** The other caller of +0xaf40d0 is +0xd4c710. It
  goes through the DLCs the player owns and gives each one's parts, if the player does not have them. It probably runs
  for command 1:228, each time the garage is entered. After a reset had removed the C3 set, it gave all four parts
  again on the next visit, with popups (0.14.1). For parts it did not give, it shows no popup. Since 0.14.2 the mod also
  hooks +0xaf40d0 itself, so neither way gives them.
- The Loghunt reward (04-101 MIND ALPHA) arrives during the results of the mission that earned it, before the garage
  and before flag 6401.
- A mission's own flags start at 2,100,000,000 + 10,000 x its `mstID`. The last four digits are the script event that
  sets the flag, and events 5400-5499 are shared by all missions. Seen in all missions won while recording:

  | Flag | Script name | When |
  |---|---|---|
  | +5401 | Accepted state complete | The player gets control |
  | +5402 | In-mission state complete | The objective is met; closing dialogue plays |
  | +5403, +5404 | Result processing: success, debriefing complete | 0 to 28 s later, with global flag 5074 |
  | +5405 | Success ending complete | 8 s after that |
  | payout | | 2 to 3 s after that |

  Being destroyed sets +5402 and +5414 at once, +5425 (failure screen) 5 s later, +5415 2 s after that, and then the
  garage loads. **+5414 is the sign of a death in a mission.** Abandoning a mission sets none of these flags.
- **These flags only report.** Setting them by hand does nothing. A state machine (ESD) starts the events of the script
  and waits for them to end.
- **Editing a mission's script does not win it.** Without its wait, an event does end at once, but only if the state
  machine starts it after the edit. In Attack the Watchpoint the enemy AC then counted as destroyed when its fight had
  only begun, and the step that opens the next door never came.
- **State machines are in `EsdRepository`**, a hash table by name: bucket count at +0x94, buckets at +0x98. A mission's
  name is `t01` and the digits of its map, so Attack the Watchpoint (`m01_02_60_00`) is `t010260000`. They have no file
  header in memory, which is why a search for its signature finds nothing.
- **Every mission shares the machines at the top.** Machine 0x7ffffffa decides the outcome. It is a win if the mission's
  own machine 7002 returns 10 or flag 5051 is on, and a failure if that returns 11 or the player's AC is destroyed. The
  garage turns 5051 off.
- **After a win, the mission's own ending runs** (machine 7021). It can wait for events that only a normal win leads to:
  in mission 3011 for event 2891. The wait is in state 10 of machine 0x7ffffffe, the same in every mission so far.
  Two more parts of the mission's own follow the win: 7004 (state 3 of 0x7ffffff4) and 7005 (state 38 of 0x7ffffff9).
  In mission 2170, 7005 waits for one of three events, for refusing or taking a deal, to set flag 8103 or 8104.
- The Loghunt reward (44-141 JVLN ALPHA) again came with the payout, 9 s after the result.
- `CSEventState` +0x24 is the current `MissionParam` row.
- Arena fights use none of these flags. Flag 2050 is on during a fight.
- `NpcParam` hit points decide the AP of ordinary enemies, but not of enemy ACs.
- CPU breakpoints crash the game as a save loads. They are not usable for tracing.
- Flag 5011 is on in the garage. 5084 is on while a sortie loads, 3200 while the garage loads.
- `PlayerGameData` +0x74 is COAM and +0x78 is all COAM earned.
- `GameDataMan` +0x108 is not a death counter, as the table has it: it is on during loading.
- Returning to the title puts flags and inventory back to their new-game state. The game therefore has a routine that
  does this, which a full wipe could use.
- The inventory holds two hidden weapons, 299100 and 299300, from the start. Resets must leave them alone.

## Deaths (recorded with 0.14.0, first try in 0.14.1)

One of each was recorded, in mission 5020 and arena fight 9410.

| What | Sign |
|---|---|
| Destroyed in a mission | Flag +5414, and AP (`PlayerGameData` +0x10) at 0 |
| Arena loss | AP at 0 in an arena row. Flag 2100203901 came on 4 s later |
| Mission abandoned | The row goes from the mission to 9001 after +5401, without +5403 or +5414 |
| Restart from a checkpoint | `CSEventState` +0x28 goes from 0 to 1, +0x34 from 0 to 256, and the row stays |

- Flag 2100203900 came on in some arena wins, but not in all. Flag 2001 is on outside of fights and says nothing.
- **The failure menu** is opened by command 1:225 with 1 as its first value, in group 0x7ffffff5 of the missions' state
  machines (37 of the 72 recorded, all the same). With 0 it opens the results after a win. The arena does not use it.
- **The ending** uses command 1:254 instead. Both call a function on the object at `CSEventMan` +0x90: 1:225 with 0 calls
  +0xb15a80, and 1:254 calls +0xb159b0. Both open the results, and both lead to the garage. After 1:254 the story's flags
  are cleared and the playthrough count goes up on the way.

What 0.14.1 tries:

- **Mission failed:** the mod drops command 1:225 with 1, and calls +0xb159b0 instead, in the same place on the game's thread.
  It finds that function and the object through the handler's code for 1:254. In Illegal Entry the menu stays.
- **Mission abandoned:** the player is in the garage without having won the mission they were in. Once the garage's menu
  opens, the mod calls the same function there. Whether it works outside of a mission is not known. (Taken out after 0.14.2.)
- **The count of playthroughs** is put back once the player has been in the garage with the new one for 0.3 s. The garage's
  state machine, which reads it, starts 0.8 s after the row changes. The parts are reset when the garage's menu opens.
- **Arena loss:** nothing.
- It records the code of both functions, of what opens the failure menu and the pause menu, and of everything that uses
  `CSEventMan`, `CSEventState` or `CSMissionMan`, and the objects behind the pause menu. The log compares flags, items and
  `PlayerGameData` from before the restart with those in the garage (KEPT), before the parts are reset.

What came of it:

- Both work. Mission 5020, failed, led to the garage in 1.7 s and to its menu in 5.6 s. Mission 7920, abandoned, started the story
  anew from the garage's menu, which opened again 5.9 s later. The playthrough count was put back both times.
- The results (`02_MissionResult`) open on the way.
- The restart turns off the story, menu and mission flags. Those of the arena and Loghunt stay, and no item changes.
- In the arena, the failure menu opened 9.5 s after AP reached 0, without command 1:225. Besides the command handler only
  +0xa61850 calls the function that makes that menu (+0xdc1e40), so it is probably what opens it there. It looks at a byte
  first, and if that is 1 calls +0xdc0c60 instead. That probably opens the results of a won fight, `02_NpcArenaResult`: they
  opened after each win recorded so far, and after neither of the two losses.

## The pause menu

- Its window is `01_MainMenu`, the same as the failure menu's, but it is not made by +0xdc1e40. What makes it is not recorded.
- Every window is opened by the function that runs its step (+0xd61af0), in its first frame. The step has the window's name at
  +0x60 and the window at +0x130. If there is no window after that, the step ends with status 3, as if it had been closed.
- So 0.15.0 ends a step of this name before it opens, unless +0xdc1e40 was called just before. Whether whoever asked for the
  menu did not mind in the test: a sound plays, and the mission or fight goes on.
- The menu is asked for by +0xd83d70, which runs once per frame, when the number at +0xd0 of the object at +0x4e15530 is 7.
  It sets that number back to 0. What sets it to 7 is not recorded.

## Photo mode instead of the pause menu (0.15.1)

- `CSPhotoModeMan` is updated once per frame by +0xa54230. If photo mode is not open (+0x10) and the flag at +0x418 is set, that
  asks +0xa54dc0 whether it can open, and calls +0xa53da0 to open it. Then it clears the flag. Both offsets are read from this code.
- The window (`02_PhotoMode`) has the same parent as the pause menu and not the pause menu itself, so it does not need that menu.
- Each time the pause menu is refused, the mod sets the flag to 1. +0xa54dc0 gets the value, and only looks at whether it is 0.
- In the test of 0.15.1 it opened 6 to 9 ms after the button, in a mission and in arena fights, and closed without trouble. Winning
  and losing worked as usual afterwards.
- If photo mode is not open after 150 ms, the mod asks again, up to 600 ms after the button. Then it gives up and clears the flag.
  Another button closes photo mode, so the pause button works again at once.

## Losing in the arena (0.15.0)

- When +0xdc1e40 is called with 1 in an arena row, the fight was lost. The mod then calls +0xb159b0, as for a lost mission,
  before the game puts the failure menu in line.
- The failure menu's step has to wait, as if it was still at work, until the row changes. Then it ends without having opened.
- If the row has not changed after 8 seconds, the menu opens after all. Once the garage's menu opens with the old count of
  playthroughs, the mod calls +0xb159b0 again from there, once. That worked in 0.14.1.

## Resetting the parts (built in 0.14.0)

The first visit to the garage, an ending and F4 all do the same, in three steps with half a second between them. Each
runs on the game's thread, in the garage:

1. Add what is missing of the kit (JAILBREAK frame, BST-G1/P10, FCS-G1/P01, AG-J-098 JOSO), without popups.
2. Put the kit on the AC with the game's function for that (+0x46e9f0), and empty the weapon slots.
3. Remove every other part, VE-60SNA included, and give a random weapon with the large popup. A part that is still on the
   AC stays. So do hidden weapons and everything that is not a part.

**Slots.** Head, core, arms and legs are 0x12 to 0x15. Booster, generator and FCS are where the AC has one now. Only tanks
have no booster; the game numbers the three one after another, so its slot is the one before the generator's.

**Noticing an ending.** `GameDataMan`+0x170 counts playthroughs from 0. It goes up by one while the won mission is still
the current one, or a moment later. Loading a save sets it as well, but only from the title screen, where it is 0. So
it counts as an ending if a won story mission was running less than 3 seconds before.

**Quitting halfway** is ignored. The garage's menu opens about 15 seconds after the ending, and the parts are reset then. If the
game is closed before that, they stay.

**VE-60SNA (R).** The garage's state machine gives it when flag 3466 comes on, but in later playthroughs it skips that step
(`f322() > 1`), because the player should still have it. If the flag comes on there and the player does not have it, the
mod gives it, with the large popup.

## The full wipe (`wipe_ng_plus_progress`)

Built in 0.16.0, not yet tried in the game: chests, the playthrough count, and the flags for endings seen (6000 to 6002), arena ranks,
Loghunt ranks and arena rewards. Still to come in 0.16.1: the arena record, OST chips, OS tuning and the Loghunt count.

- **When:** 0.3 s after the player's arrival in the garage, in place of putting the playthrough count back. The garage's state
  machine starts about 0.5 s later.
- **Flags that come back:** the garage turns on a flag whose rank or opponent was reached before, as the game still has the
  record. Until the next mission begins, the mod gives no reward for such a flag.
- **Recording:** every 2 s, what changes in the objects from +0x38 to +0xa0 of `GameDataMan` and all they lead to (`PROGRESS` in the log).
  F9 logs all of it. The code of +0x47d900 and of the functions that use `GameDataMan` is saved too.

- **Chests:** `ItemLotParam` has a flag for each pickup, which comes on when it is taken: 206 flags from 4000 to 4487, and 12 of
  tests and missions. The story's restart leaves them on. Seen so far: 4470 to 4473 (parts), 4166 and 4196 (archive data).
- **Flags that also stay on:** arena 6050 to 6056, Loghunt 6401 to 6403, arena rewards 6447, an ending 6000. 2040, 6200 to 6260, 6462, 65xx and
  66xx stay too; what they are for is not known.
- **Playthroughs:** `GameDataMan` +0x170. **COAM** is left alone.
- **OST chips:** `UnlockParam_OsPoint` ties them to opponents by row of `ArenaParam`, and `OsReinforcePoint` says how many each
  gives. So they seem to follow from the arena record instead of being saved as a number. Not confirmed.
  After a wipe there are 0 chips, OS tuning is undone, and the arena is as if no opponent was ever beaten, so that all chips
  can be earned again.
- **Arena record, Loghunt count, OS tuning:** in objects that `GameDataMan` points to, from +0x38 to +0xa0. Loghunt is +0x40,
  and the code for the end of an arena fight uses +0x48. What the others hold is not known.
- **The game's own way:** +0x47d900 clears all of these objects, each with a function of its own. +0x47e840 calls it for a new game
  and at the title. Calling it whole could also clear paint, emblems or AC designs, so only the right ones are to be called.

## Open questions

- Can the results be skipped on the way to a new start?
- What is flag 3135 for? It comes on with the mission menu.
- Does the game remove C3 parts from players without the DLC?
