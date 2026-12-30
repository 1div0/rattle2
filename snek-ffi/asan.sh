#!/usr/bin/env bash
# Print the resource directory containing the runtime to preload. MIR2LLVM_CLANG is unwrapped and lacks the Linux runtime.
set -euo pipefail
if [ "$(uname)" = Darwin ]; then
	lib=lib/darwin/libclang_rt.asan_osx_dynamic.dylib
else
	lib=lib/linux/libclang_rt.asan-$(uname -m).so
	if clang --version 2>/dev/null | grep -q 'clang version 23\.' && resources=$(clang -print-resource-dir) && [ -f "$resources/$lib" ]; then
		echo "$resources"
		exit
	fi
fi
resources=$(nix develop .#llvm --command clang -print-resource-dir)
[ -f "$resources/$lib" ] || { echo "Missing AddressSanitizer runtime $resources/$lib" >&2 && exit 1; }
echo "$resources"
