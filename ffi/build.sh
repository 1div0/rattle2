#!/usr/bin/env bash
# Build the combined web package from the current snek js backend.
set -euo pipefail
cd "$(dirname "$0")/.."
exec rattle/snek.sh js ffi --out "${1:?output directory required}"
