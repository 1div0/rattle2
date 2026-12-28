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
cargo build -q -p mir2llvm --example hosted
for mode in release asan; do
	options=()
	if [[ $mode == asan ]]; then
		options+=(--asan)
	fi
	# LLVM optimizes a single unit with the runtime, but not with AddressSanitizer.
	for units in 1 4; do
		"${CARGO_TARGET_DIR:-target}/debug/examples/hosted" "${options[@]}" --program .tmp/hosted.json hosted::main "$units" "$work/hosted"
		mkdir "$work/$mode-$units"
		(cd "$work/$mode-$units" && HOSTED=a=b ../hosted 'two words') >"$work/output"
		diff -u "$work/expected" "$work/output"
		echo "$target $mode passed with $units units"
	done
done
