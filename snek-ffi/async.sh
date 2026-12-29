#!/usr/bin/env bash
# Exercise the C and C++ async ABI under AddressSanitizer and ThreadSanitizer. `mir2llvm` only instruments for the first, so
# ThreadSanitizer sees the C and C++ around the library and what the library calls of libc, but not its own accesses.
set -euo pipefail

cd "$(dirname "$0")/.."
mkdir -p .tmp
out=$(mktemp -d "$PWD/.tmp/snek-ffi-async.XXXXXX")
trap 'rm -rf "$out"' EXIT

snek=${SNEK_BIN:-}
if [ -z "$snek" ]; then
	cargo build -q -p snek
	snek=${CARGO_TARGET_DIR:-target}/debug/snek
fi

"$snek" ffi lent --lang c,cpp --out "$out/include" >/dev/null
"$snek" c lent_c --level 1 --out "$out/asan" --sanitize >/dev/null
"$snek" c lent_c --level 1 --out "$out/plain" >/dev/null

for mode in address thread; do
	case $mode in
	address)
		library=$out/asan
		flags=(-fsanitize=address -fsanitize=undefined)
		environment=(ASAN_OPTIONS=detect_leaks=1)
		;;
	thread)
		library=$out/plain
		flags=(-fsanitize=thread)
		environment=(TSAN_OPTIONS=halt_on_error=1)
		;;
	esac
	cc -std=c11 -D_GNU_SOURCE -Wall -Wextra -Werror "${flags[@]}" \
		-I "$out/include/include" -I snek-ffi/replay snek-ffi/replay/async.c \
		"$library/liblent_c.so" -Wl,-rpath,"$library" -pthread -o "$out/async-c-$mode"
	c++ -std=c++23 -Wall -Wextra -Werror "${flags[@]}" \
		-I "$out/include/include" -I snek-ffi/replay snek-ffi/replay/async.cpp \
		"$library/liblent_c.so" -Wl,-rpath,"$library" -pthread -o "$out/async-cpp-$mode"
	env "${environment[@]}" "$out/async-c-$mode"
	env "${environment[@]}" "$out/async-cpp-$mode"
done
