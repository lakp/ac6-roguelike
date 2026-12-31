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
printf '[diagnostics]\npoll_interval_ms=50\nstartup_delay_ms=0\nwindow_timeout_ms=0\n' > "$dir/ac6-roguelike.ini"
(cd "$dir" && "${clean[@]}" timeout 90 xvfb-run -a wine smoke-host.exe)

CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER="${clean[*]} wine" cargo test -q -p ac6-roguelike --target "$target"

log="$dir/ac6-roguelike.log"
cat "$log"
status=0
while IFS= read -r want; do
    grep -qF -- "$want" "$log" || { echo "MISSING: $want" >&2; status=1; }
done <<'WANT'
EventFlagMan: ok
AddItem: ok
grant hook: installed
3400 on  <clear: Illegal Entry>
"AG-J-098 JOSO" (0x53dfd240) x1
FLAG 3409 ON  <first garage visit>
"RF-024 TURNER (R)" (0x0098bdf4): 0 -> 1
DATA GameDataMan+0x40: 0 -> 1
"VE-60SNA (R)" (0x01cde230) x1 from +
saved the code of
F2: set 2101405402
FLAG 2101405402 ON  <mission: in-mission part over>
F2: the game set 2101405404 by itself
F2: the game set 2101405405 by itself
F2: WORKED
F2: ignored, no mission is running
WANT
grep -qE "^[0-9a-f]+ 8b01" "$dir/ac6-roguelike.code.txt" || { echo "MISSING: AddItem code" >&2; status=1; }
if grep -q PANIC "$log"; then echo "PANIC in log" >&2; status=1; fi
[ "$status" = 0 ] && echo "smoke test passed"
exit "$status"
