#!/usr/bin/env bash
# Builds the DLL and zips it with its settings and me3 profile into target/.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo dll
python3 - <<'PY'
import zipfile
with zipfile.ZipFile("target/ac6-roguelike.zip", "w", zipfile.ZIP_DEFLATED) as z:
    for path in (
        "target/x86_64-pc-windows-gnu/release/ac6_roguelike.dll",
        "dist/ac6-roguelike.ini",
        "dist/ac6-roguelike.me3",
        "NOTICE.md",
    ):
        z.write(path, "ac6-roguelike/" + path.rsplit("/", 1)[-1])
PY
echo "wrote target/ac6-roguelike.zip"
