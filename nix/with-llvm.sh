#!/usr/bin/env bash
# Run from the repository root. The default dev shell already has the cross compiler and LLVM tools.
set -euo pipefail
if [ -n "${MIR2LLVM_CLANG:-}" ] && command -v llc >/dev/null 2>&1; then
	exec "$@"
fi
exec nix develop .#llvm --command "$@"
