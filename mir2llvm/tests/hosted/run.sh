#!/usr/bin/env bash
# Run with the llvm dev shell from the repository root on a supported host after generate.sh.
set -euo pipefail
case "$(uname -s):$(uname -m)" in
Linux:x86_64) target=linux-x64 ;;
Linux:aarch64) target=linux-arm64 ;;
Darwin:arm64) target=mac-arm64 ;;
*)
	echo "unsupported hosted test host" >&2
	exit 1
	;;
esac
fixture=mir2llvm/tests/hosted
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The pinned native binary drains the worker list. Our atexit hook also drains the main thread's list.
cat "$fixture/expected.txt" >"$work/expected"
echo 'drop 1' >>"$work/expected"
cargo build -q -p mir2llvm --example emit --example hosted
for mode in release asan; do
	passes='default<O2>'
	if [[ $mode == asan ]]; then
		passes+=,asan
	fi
	if [[ $mode == asan ]]; then
		"${CARGO_TARGET_DIR:-target}/debug/examples/emit" --target "$target" --mir .tmp/hosted.json \
			--hosted hosted::main --asan >"$work/hosted.ll"
	else
		"${CARGO_TARGET_DIR:-target}/debug/examples/emit" --target "$target" --mir .tmp/hosted.json \
			--hosted hosted::main >"$work/hosted.ll"
	fi
	grep -q 'call ptr @mir2llvm_allocate(' "$work/hosted.ll"
	opt -passes="$passes" "$work/hosted.ll" -o "$work/hosted.bc"
	llc -O2 -relocation-model=pic -filetype=obj "$work/hosted.bc" -o "$work/hosted.o"
	if [[ $mode == asan ]]; then
		clang -std=c23 -O2 -Wall -Wextra -Werror -pthread -fsanitize=address,undefined \
			-fno-sanitize-recover=all "$work/hosted.o" mir2llvm/src/{runtime,hosted}.c -lm -o "$work/hosted"
	else
		clang -std=c23 -O2 -Wall -Wextra -Werror -pthread "$work/hosted.o" \
			mir2llvm/src/{runtime,hosted}.c -lm -o "$work/hosted"
	fi
	mkdir "$work/$mode"
	(cd "$work/$mode" && HOSTED=a=b ../hosted 'two words') >"$work/output"
	diff -u "$work/expected" "$work/output"
	echo "$target $mode passed"
	if [[ $mode == asan ]]; then
		"${CARGO_TARGET_DIR:-target}/debug/examples/hosted" --asan --program .tmp/hosted.json hosted::main 4 "$work/parallel"
	else
		"${CARGO_TARGET_DIR:-target}/debug/examples/hosted" --program .tmp/hosted.json hosted::main 4 "$work/parallel"
	fi
	mkdir "$work/$mode-units"
	(cd "$work/$mode-units" && HOSTED=a=b ../parallel 'two words') >"$work/output"
	diff -u "$work/expected" "$work/output"
	echo "$target $mode parallel passed"
done
