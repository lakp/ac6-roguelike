# Design

Target: App Ver. 90, Regulation Ver. 1.09.1.

## Rules

- **Start:** the FINDER EYE / ORBITER / TOOL ARM / CRAWLER starter frame is replaced with JAILBREAK.
- **First garage visit:** the player has the starter kit (JAILBREAK frame, BST-G1/P10, FCS-G1/P01,
  AG-J-098 JOSO) and one random weapon.
- **Mission cleared:** one random part the player does not own, announced with a game popup.
- **Arena wins** give no part.
- **Never unlocked:** shop, training, mission replay.
- **Loghunt rewards and chests that contain parts:** replaced with a random part, or disabled in the ini.
  Chests holding anything else are untouched.
- **MELANDER C3:** only from random drops, whether or not the player owns the DLC. Every other route is blocked.
- **VE-60SNA, left and right:** never drawn at random. The game grants them as usual.
- **Left and right versions** of a weapon are separate parts.
- **Random starting weapon:** anything but a shield. EULE/60D counts as a weapon. A weapon the starter
  kit cannot power is redrawn (VE-60LCA on the numbers seen so far).
- **Ending:** parts reset to the starter kit plus a random weapon. Everything else is kept.
- **Death:** any mission failure or arena loss. Parts reset as above, and the story restarts:

  | `wipe_ng_plus_progress` | `false` (default) | `true` |
  |---|---|---|
  | Story | Start of the current playthrough | Start of the first playthrough |
  | Playthrough count | Kept | Wiped |
  | COAM, Loghunt, arena, OST chips, OS tuning | Kept | Wiped |

- **Debug keys:** F1 awards a random part; F2 completes the current mission.

Assumed, not confirmed: abandoning a mission is a failure; failing the opening mission restarts it.

## Approach

| Feature | Approach |
|---|---|
| Menu locks | Point rows of `UnlockParam_MenuCommand` at a flag that is never set (shop 3127, replay 3134) |
| Starter frame | Edit `CharaInitParam` 30000020 in memory |
| Chests, Loghunt, C3 | One filter on the game's part grants: allow, replace or block |
| Resets | The game's own functions, not save snapshots. A small marker file finishes a reset interrupted by quitting |

## Confirmed on 1.09.1

From a new game played through the first six missions, one failure and one abandoned mission:

- All five function patterns match and resolve to one address each.
- Menu locks match the modded file they were first read from, except that shop row 10052 also uses flag 3127.
- **None of the part gains went through `AddItem`**: not the shop, the Loghunt reward or the C3 set. A filter there
  would miss them.
- The C3 set arrives on the first garage visit, with flag 3400.
- The Loghunt reward (04-101 MIND ALPHA) arrives during the results of the mission that earned it, before the garage
  and before flag 6401.
- Flag 5074 comes on when a mission is won, 7 to 10 seconds before the payout. It stayed off for the failure and
  the abandoned mission.
- Flag 5011 is on in the garage. 5084 is on while a sortie loads, 3200 while the garage loads.
- `PlayerGameData` +0x74 is COAM and +0x78 is all COAM earned.
- `GameDataMan` +0x108 is not a death counter, as the table has it: it is on during loading.
- Returning to the title puts flags and inventory back to their new-game state. The game therefore has a routine that
  does this, which a full wipe could use.
- The inventory holds two hidden weapons, 299100 and 299300, from the start. Resets must leave them alone.

## Open questions

- Does setting flag 5074 end a mission, or does the game only report with it?
- What does write the inventory, for each way of getting a part?
- What unlocks training? Flag 3135 comes on with the mission menu and has no known use yet.
- Which value counts playthroughs, and what does the game reset when NG+ starts?
- Does the game remove C3 parts from players without the DLC?
