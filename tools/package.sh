#!/usr/bin/env bash
# Builds the DLL and zips it with its settings and me3 profile into target/.
# With --diagnostics, builds the version for developers. Do not publish that one, see docs/diagnostics.md.
set -euo pipefail
cd "$(dirname "$0")/.."
name=ac6-roguelike
features=()
case "${1:-}" in
"") ;;
--diagnostics)
    name=ac6-roguelike-dev
    features=(--features diagnostics)
    ;;
*)
    echo "usage: $0 [--diagnostics]" >&2
    exit 2
    ;;
esac
cargo dll "${features[@]}"
python3 - "$name" <<'PY'
import re
import sys
import zipfile

name = sys.argv[1]
version = re.search(r'^version = "(.+)"', open("Cargo.toml").read(), re.M)[1]
ini = open("dist/ac6-roguelike.ini").read()
if name.endswith("-dev"):
    # What the developer build sets for testing. The rest is as in the public one.
    settings = {
        "pause_button": "pause_menu",
        "log": "true",
        "keys": "true",
        "lock_menus": "false",
        "unlock_arena": "true",
    }
    for key, value in settings.items():
        ini, found = re.subn(rf"^{key} = .*$", f"{key} = {value}", ini, flags=re.M)
        assert found == 1, f"{key} is not in the .ini once"
    ini += open("dist/diagnostics.ini").read()
path = f"target/ac6-roguelike-{version}{name.removeprefix('ac6-roguelike')}.zip"
with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
    z.write("target/x86_64-pc-windows-gnu/release/ac6_roguelike.dll", f"{name}/ac6_roguelike.dll")
    z.writestr(f"{name}/ac6-roguelike.ini", ini)
    z.write("dist/ac6-roguelike.me3", f"{name}/ac6-roguelike.me3")
    z.write("NOTICE.md", f"{name}/NOTICE.md")
print("wrote", path)
PY
