#!/usr/bin/env bash
# Needs wine and xvfb. Loads the DLL into a stand-in for the game under Wine and checks its log, for the public build
# and the one for developers. Also runs the tests that need Windows.
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-gnu
out="target/$target/release"

dir=$(mktemp -d)
# A minimal environment: some variables make Wine 9.0 abort before running anything.
clean=(env -i HOME="$HOME" PATH="$PATH" WINEDEBUG=-all)
prefixes=("$dir/wine-public" "$dir/wine-dev" "$dir/wine-tests" "$dir/wine-quiet")
stop() {
    for prefix in "${prefixes[@]}"; do "${clean[@]}" WINEPREFIX="$prefix" wineserver -k 2>/dev/null || true; done
    rm -rf "$dir"
}
trap stop EXIT

cargo build --release -p smoke-host --target "$target"
mkdir "$dir/public" "$dir/dev" "$dir/quiet"
cargo dll
cp "$out/"{ac6_roguelike.dll,smoke-host.exe} "$dir/public"
cp "$out/"{ac6_roguelike.dll,smoke-host.exe} "$dir/quiet"
cargo dll --features diagnostics
cp "$out/"{ac6_roguelike.dll,smoke-host.exe} "$dir/dev"
jobs=()
for build in public dev; do
    cat > "$dir/$build/ac6-roguelike.ini" <<'INI'
[gameplay]
pause_button=photo_mode
wipe_ng_plus_progress=true
[rewards]
parts_per_chest=7
parts_per_loghunt_reward=3
weapon_odds=0
balance_slots=100
[debug]
keys=true
unlock_all=true
[diagnostics]
save_code=true
INI
    # Each has a display and a Wine of its own, so they can run side by side.
    (cd "$dir/$build" && "${clean[@]}" WINEPREFIX="$dir/wine-$build" timeout 120 xvfb-run -a wine smoke-host.exe) &
    jobs+=($!)
done
# The public build again, with nothing but the log turned off.
printf '[debug]\nlog = false\n' > "$dir/quiet/ac6-roguelike.ini"
(cd "$dir/quiet" && "${clean[@]}" WINEPREFIX="$dir/wine-quiet" timeout 120 xvfb-run -a wine smoke-host.exe without-log) &
jobs+=($!)

for features in "" "ac6-roguelike/diagnostics"; do
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER="${clean[*]} WINEPREFIX=$dir/wine-tests wine" \
        cargo test -q -p ac6-roguelike -p ac6rl-game --features "$features" --target "$target"
done
for job in "${jobs[@]}"; do wait "$job"; done

status=0
fail() {
    echo "$*" >&2
    status=1
}
# Checks that the log of a build has each of the lines.
expect() {
    while IFS= read -r want; do
        grep -qF -- "$want" "$dir/$1/ac6-roguelike.log" || fail "MISSING in $1: $want"
    done
}
for build in public dev; do
    log="$dir/$build/ac6-roguelike.log"
    echo "=== $build"
    cat "$log"
    if grep -q PANIC "$log"; then fail "PANIC in the log of $build"; fi
    expect "$build" <<'WANT'
WARNING: ac6-roguelike.ini: [rewards] weapon_odds = 0 is unknown
WARNING: ac6-roguelike.ini: [rewards] ignore_starting_parts was missing, now true
ac6-roguelike.ini was brought up to date
WARNING: this version of the game was not tested
WARNING: copy protection is active
ERROR: a new game starts as in the unmodded game, the tables are not loaded
JAILBREAK" (0x1308ac20): BLOCKED
"VE-60SNA (R)" (0x01cde230): BLOCKED
was undone by the game, seen in the garage, installed again
CHEST: gives 
CHEST: adding 
LOGHUNT: adding 
(0x009ae138) BLOCKED, due for Weapon 10150200
F2: told the game to win the mission: true
F2: the mission is over, flag reset: true
F1: ignored, only works in the garage and during missions
F1: adding 
F4: ignored, only works in the garage
F4: the parts go back to the starter kit
ERROR: the parts stay, what removing them takes was not found with certainty
START: adding Weapon
===== MARKER 2 =====
ERROR: a mission was lost, but the story stays, its row is not known
ERROR: the pause menu opens as usual, the failure menu's function was not found
ERROR: photo mode does not open instead of the pause menu, its flag was not found
ERROR: a death is no full wipe, only the parts are reset, ClearProgress
ERROR: the arena's opponents still have to be beaten in order, ShowOpponent
ERROR: only missions that were cleared can be replayed, MissionMenu
WANT
done

expect public <<'WANT'
WARNING: ac6-roguelike.ini: [diagnostics] save_code = true is unknown
WANT
# The .ini has the settings from before, and the new ones.
ini="$dir/public/ac6-roguelike.ini"
for line in "pause_button = photo_mode" "parts_per_chest = 7" "balance_slots = 100" "ignore_starting_parts = true" "log = true"; do
    grep -qxF -- "$line" "$ini" || fail "MISSING in the repaired .ini: $line"
done
if grep -q "weapon_odds\|save_code" "$ini"; then fail "the repaired .ini has unknown settings"; fi
grep -qxF "log = false" "$dir/quiet/ac6-roguelike.ini" || fail "the repair turned the log on"
# Nothing of the recording may be in the public build.
for text in COMMAND FLAG INVENTORY WINDOW "CALL " "hook: installed" "singletons:"; do
    if grep -qF -- "] $text" "$dir/public/ac6-roguelike.log"; then fail "the public log has lines with $text"; fi
done
for text in code.txt scripts.txt machines.txt menus.txt "FAILURE MENU" "first garage visit" "PlayerGameData+"; do
    if grep -qaF -- "$text" "$dir/public/ac6_roguelike.dll"; then fail "the public DLL contains $text"; fi
    grep -qaF -- "$text" "$dir/dev/ac6_roguelike.dll" || fail "the check for $text does not work"
done
files=$(cd "$dir/public" && echo ac6-roguelike*)
[ "$files" = "ac6-roguelike.ini ac6-roguelike.log" ] || fail "WRONG: files next to the public DLL: $files"
files=$(cd "$dir/quiet" && echo ac6-roguelike*)
[ "$files" = ac6-roguelike.ini ] || fail "WRONG: files next to the DLL without a log: $files"

expect dev <<'WANT'
, developer build
EventFlagMan: ok
AddItem: ok
AddItem hook: installed
AddItemAnnounced: ok
AddItemAnnounced hook: installed
code of ResetPlayer: 1 functions saved
ResetPlayer hook: installed
START: the game resets the player, mode 2, row 800
NewInventoryEntry hook: installed
3400 on  <clear: Illegal Entry>
"AG-J-098 JOSO" (0x53dfd240) x1
FLAG 3409 ON  <first garage visit>
"RF-024 TURNER (R)" (0x0098bdf4): 0 -> 1
DATA GameDataMan+0x40: 0 -> 1
"VE-60SNA (R)" (0x01cde230) x1 from +
AddFromChest hook: installed
Checks { intact: 1, disabled: 0 }
fixed parts are blocked
the table for commands has its entry at +
DlcParts hook: installed
RunWindow hook: installed
WINDOW 01_GarageTopMenu opened
CALL AddFromChest 
EmptyChest hook: installed
GiveLoghuntRewards hook: installed
LOGHUNT results: 1 reward(s) due, reached: [Weapon 10150200
LOGHUNT results: 0 reward(s) due, reached: [Weapon 10150200
COMMAND 250 [1, 50900000, 1]
COMMAND 251 [
COMMAND 225 [1, 0, 1]
deaths: a lost mission starts the story anew
the story starts anew with +
RequestMenu hook: skipped
CALL AddItemAnnounced 
CALL NewInventoryEntry x7 from +
, 1 new, searched
WANT
# The function's first bytes are the hook's.
grep -qE '^[0-9a-f]+ .*4156415748' "$dir/dev/ac6-roguelike.code.txt" || fail "MISSING: caller's code"
# Saved once, although it is searched for twice. Damaged leftovers of copies can turn up as well.
[ "$(grep -cE '^marker [0-9a-f]+ 4556440000ff01ff.*ed5eed5e$' "$dir/dev/ac6-roguelike.scripts.txt")" = 1 ] ||
    fail "WRONG: scripts file"
[ "$status" = 0 ] && echo "smoke test passed"
exit "$status"
