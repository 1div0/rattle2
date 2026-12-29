#!/usr/bin/env bash
# Run one Cargo task in an exclusive lane of the checkout's bounded target pool.
# The lock is held for the whole command, so Cargo never mixes incompatible
# flags or profiles in a target directory.
set -euo pipefail

root=$(cd -- "$(dirname -- "$0")/.." && pwd)
exec python3 "$root/just/cargo-lane.py" "$@"
