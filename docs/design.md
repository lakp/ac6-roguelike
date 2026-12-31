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

## Open questions for the diagnostic build

- Do the known function patterns match exactly once on 1.09.1?
- Which callers grant chest parts, Loghunt rewards, C3 and VE-60SNA?
- What unlocks training?
- Which value counts playthroughs, and what does the game reset when NG+ starts?
- Are the param rows the same in an unmodified game? They were first read from a modded file.
- Does the game remove C3 parts from players without the DLC?
