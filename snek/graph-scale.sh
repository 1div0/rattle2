#!/usr/bin/env bash
# Spike only. Run after building snek and installing the matching runner.
# Pass the absolute paths to snek and a native runner with the graph changes.
set -euo pipefail
cd "$(dirname "$0")/.."
snek=$(realpath "$1")
runner=$(realpath "$2")
root=$(mktemp -d "$PWD/.tmp/graph.XXXXXXXX")
trap 'rm -rf "$root"' EXIT
python -B - "$root" <<'PY'
from pathlib import Path
import sys
sys.path.insert(0, "snek")
import scale
scale.make(Path(sys.argv[1]) / "checkout", 500)
PY
mkdir -p "$root/cache/snek"
for part in git rattle runners; do
    ln -s "${XDG_CACHE_HOME:-$HOME/.cache}/snek/$part" "$root/cache/snek/$part"
done
export XDG_CACHE_HOME="$root/cache" CARGO_MANIFEST_DIR="$root/checkout"
unset SNEK_RUNNER SNEK_GRAPH_SCALE
cd "$root/checkout"
command=("$snek" status --target mir --json)
SNEK_RUNNER=rust "${command[@]}" > "$root/bootstrap"
"${command[@]}" > "$root/default"
SNEK_RUNNER="$runner" "${command[@]}" > "$root/plan"
SNEK_GRAPH_SCALE=1 SNEK_RUNNER="$runner" "${command[@]}" > "$root/graph"
for path in default plan graph; do
    cmp "$root/bootstrap" "$root/$path"
done
python -c 'import json, sys
rows = json.load(sys.stdin)
assert len(rows) == 500 and all(row["status"] == "unknown" for row in rows)' < "$root/graph"
hyperfine --shell=none --warmup 1 --runs 7 \
    "env SNEK_RUNNER=rust \"${snek}\" status --target mir --json" \
    "\"${snek}\" status --target mir --json" \
    "env SNEK_RUNNER=\"${runner}\" \"${snek}\" status --target mir --json" \
    "env SNEK_GRAPH_SCALE=1 SNEK_RUNNER=\"${runner}\" \"${snek}\" status --target mir --json"
