#!/usr/bin/env bash
# Called by test.sh, which has built the shared libraries, snek and replay.
# Check a separate Swift client, so private initializers and pointers stay private.
set -euo pipefail
out=$1
snek=$2
writer=$3

for name in slab moq_wire kept; do
	"$snek" ffi "$name" --lang swift --out "$out/$name-swift"
done
for name in slab moq_wire; do "$writer" --swift "rattle/$name" >"$out/$name-swift/replay.swift"; done
# ThreadSanitizer instruments the Swift client and binding. LLVM can only
# instrument the C library with AddressSanitizer, which cannot coexist with it.
for name in slab kept; do
	nix develop .#llvm --command "$snek" c "${name}_c" --level 1 --out "$out/plain-$name"
done
if [ "$(uname)" = Darwin ]; then
	exec snek-ffi/swift/run.sh "$out"
fi
exec nix develop .#swift --command snek-ffi/swift/run.sh "$out"
