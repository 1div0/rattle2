#!/usr/bin/env bash
# static.sh EXECUTABLE
#
# Fails unless this is an ARM64 executable that runs on any Linux: it names no loader, library or path of Nix.
set -euo pipefail

headers=$(llvm-readobj --elf-output-style=GNU --file-header --program-headers --dynamic "$1")
grep -q 'Machine:.*AArch64' <<<"$headers" || {
	echo "error: $1 is not an AArch64 executable" >&2; exit 1
}
if grep -E 'INTERP|NEEDED|RPATH|RUNPATH' <<<"$headers" >&2 || LC_ALL=C grep -aq /nix/store "$1"; then
	echo "error: $1 needs something of this host" >&2
	exit 1
fi
