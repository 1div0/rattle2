#!/usr/bin/env bash
# Run with the llvm dev shell from the repository root on either Linux target after generate.sh.
set -euo pipefail
case $(uname -m) in
x86_64) target=linux-x64 ;;
aarch64) target=linux-arm64 ;;
*) exit 1 ;;
esac
fixture=mir2llvm/tests/hosted
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The pinned native binary drains the worker list. Our atexit hook also drains the main thread's list.
cat "$fixture/expected.txt" >"$work/expected"
echo 'drop 1' >>"$work/expected"
cargo build -q -p mir2llvm --example emit
for mode in release asan; do
	flags=()
	sanitize=()
	passes='default<O2>'
	if [[ $mode == asan ]]; then
		flags=(--asan)
		sanitize=("-fsanitize=address,undefined" "-fno-sanitize-recover=all")
		passes+=,asan
	fi
	"${CARGO_TARGET_DIR:-target}/debug/examples/emit" --target "$target" --mir .tmp/hosted.json \
		--hosted hosted::main "${flags[@]}" >"$work/hosted.ll"
	grep -q 'call ptr @mir2llvm_allocate(' "$work/hosted.ll"
	opt -passes="$passes" "$work/hosted.ll" -o "$work/hosted.bc"
	llc -O2 -relocation-model=pic -filetype=obj "$work/hosted.bc" -o "$work/hosted.o"
	clang -std=c23 -O2 -Wall -Wextra -Werror -pthread "${sanitize[@]}" "$work/hosted.o" \
		mir2llvm/src/{runtime,hosted}.c -lm -o "$work/hosted"
	mkdir "$work/$mode"
	(cd "$work/$mode" && HOSTED=a=b ../hosted 'two words') >"$work/output"
	diff -u "$work/expected" "$work/output"
	echo "$target $mode passed"
done
