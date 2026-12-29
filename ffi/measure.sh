#!/usr/bin/env bash
# Keep the historical command path while measurements live with the bindings.
set -euo pipefail
cd "$(dirname "$0")/.."
exec snek-ffi/javascript/measure.sh "$@"
