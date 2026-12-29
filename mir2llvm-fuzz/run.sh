#!/usr/bin/env bash
# run.sh ARGUMENT...
#
# Runs the fuzzer with the solvers, and for --tier2 with Rattle's compiler and interpreter, which only Linux has.
set -euo pipefail

cd "$(dirname "$0")/.."
for argument in "$@"; do
	[ "$argument" = --tier2 ] || continue
	if ! rattle/snek.sh toolchain --can-prove; then
		echo "error: Rattle's compiler doesn't run here, so --tier2 needs x86-64 or ARM64 Linux" >&2
		exit 1
	fi
	rattle/snek.sh toolchain
	rattle/corpus/stage.sh fuzz
	pins=$(rattle/snek.sh pins)
	eval "$pins"
	export STDLIB
	break
done
cargo build -q -p mir2llvm-fuzz
# with-llvm.sh, as the AddressSanitizer of Darwin's own clang can stall before main.
exec nix develop .#tv --command nix/with-llvm.sh quest gate "${CARGO_TARGET_DIR:-target}/debug/mir2llvm-fuzz" "$@"
