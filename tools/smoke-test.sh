#!/usr/bin/env bash
# Needs wine and xvfb. Loads the DLL into a stand-in for the game under Wine and checks its log.
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-gnu
cargo dll
cargo build --release -p smoke-host --target "$target"

dir=$(mktemp -d)
# A minimal environment: some variables make Wine 9.0 abort before running anything.
clean=(env -i HOME="$HOME" PATH="$PATH" WINEPREFIX="$dir/prefix" WINEDEBUG=-all)
trap '"${clean[@]}" wineserver -k 2>/dev/null || true; rm -rf "$dir"' EXIT
cp "target/$target/release/"{ac6_roguelike.dll,smoke-host.exe} "$dir"
printf '[gameplay]\nwipe_ng_plus_progress=true\n[rewards]\nparts_per_chest=7\nparts_per_loghunt_reward=3\nweapon_odds=0\ninternal_odds=0\n[diagnostics]\npoll_interval_ms=50\nstartup_delay_ms=0\nwindow_timeout_ms=0\n' > "$dir/ac6-roguelike.ini"
(cd "$dir" && "${clean[@]}" timeout 90 xvfb-run -a wine smoke-host.exe)

CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER="${clean[*]} wine" cargo test -q -p ac6-roguelike -p ac6rl-game --target "$target"

log="$dir/ac6-roguelike.log"
cat "$log"
status=0
while IFS= read -r want; do
    grep -qF -- "$want" "$log" || { echo "MISSING: $want" >&2; status=1; }
done <<'WANT'
EventFlagMan: ok
AddItem: ok
AddItem hook: installed
AddItemAnnounced: ok
AddItemAnnounced hook: installed
code of ResetPlayer: 1 functions saved
ResetPlayer hook: installed
START: the game resets the player, mode 2, row 800
ERROR: a new game starts as in the unmodded game, the tables are not loaded
NewInventoryEntry hook: installed
3400 on  <clear: Illegal Entry>
"AG-J-098 JOSO" (0x53dfd240) x1
FLAG 3409 ON  <first garage visit>
"RF-024 TURNER (R)" (0x0098bdf4): 0 -> 1
DATA GameDataMan+0x40: 0 -> 1
"VE-60SNA (R)" (0x01cde230) x1 from +
AddFromChest hook: installed
Checks { intact: 1, disabled: 0 }
WARNING: copy protection is active
fixed parts are blocked, in the table at +
GiveFixedPart hook: installed, the parts of DLCs are blocked
MELANDER C3" (0x12faf1ac): BLOCKED
JAILBREAK" (0x1308ac20): BLOCKED
"VE-60SNA (R)" (0x01cde230): BLOCKED
was undone by the game, seen in the garage, installed again
CALL AddFromChest 
EmptyChest hook: installed
GiveLoghuntRewards hook: installed
CHEST: gives Protector
CHEST: adding Protector
LOGHUNT: adding Protector
LOGHUNT results: 1 reward(s) due, reached: [Weapon 10150200
(0x009ae138) BLOCKED, due for Weapon 10150200
LOGHUNT results: 0 reward(s) due, reached: [Weapon 10150200
F2: told the game to win the mission: true
F2: the mission is over, flag reset: true
popup: not available, its functions were not found with certainty
F1: ignored, only works in the garage and during missions
F1: adding Protector
F4: ignored, only works in the garage
COMMAND 250 [1, 50900000, 1]
COMMAND 251 [
deaths: a lost mission starts the story anew, with +
ERROR: a mission was lost, but the story stays, its row is not known
ERROR: the pause menu opens as usual, the failure menu's function was not found
RequestMenu hook: skipped
ERROR: photo mode does not open instead of the pause menu, its flag was not found
COMMAND 225 [1, 0, 1]
a death also resets chests and progress (wipe_ng_plus_progress): true
ERROR: a full wipe keeps arena, Loghunt, OS Tuning and OST chips, ClearProgress
CALL AddItemAnnounced 
CALL NewInventoryEntry x7 from +
, 1 new, searched
WANT
# The function's first bytes are the hook's.
grep -qE '^[0-9a-f]+ .*4156415748' "$dir/ac6-roguelike.code.txt" || { echo "MISSING: caller's code" >&2; status=1; }
# Saved once, although it is searched for twice. Damaged leftovers of copies can turn up as well.
[ "$(grep -cE '^marker [0-9a-f]+ 4556440000ff01ff.*ed5eed5e$' "$dir/ac6-roguelike.scripts.txt")" = 1 ] ||
    { echo "WRONG: scripts file" >&2; status=1; }
if grep -q PANIC "$log"; then echo "PANIC in log" >&2; status=1; fi
[ "$status" = 0 ] && echo "smoke test passed"
exit "$status"
