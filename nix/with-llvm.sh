#!/usr/bin/env bash
# Run from the repository root. The default dev shell already has the cross compiler and LLVM tools.
set -euo pipefail
if [ -n "${MIR2LLVM_CLANG:-}" ] && command -v llc >/dev/null 2>&1 &&
	{ [ "$(uname)" != Darwin ] || clang --version 2>/dev/null | grep -q 'clang version 23\.'; }; then
	exec "$@"
fi
exec nix develop .#llvm --command "$@"
