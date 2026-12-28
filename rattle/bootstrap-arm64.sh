#!/usr/bin/env bash
# bootstrap-arm64.sh PACKAGES OUTPUT
#
# Builds the native ARM64 compiler, which no proof covers. Linux gets one static executable that needs no library or loader of the
# host. macOS gets a native Mach-O executable with its own LC_UUID.
# PACKAGES is the folder that `packages.sh` wrote, of which this reads `rattle.hosted.json` and `antt.shims`.
# Run it in the bootstrap shell on Linux, or the LLVM shell on macOS.
set -euo pipefail

[ $# = 2 ] || {
	echo "usage: $0 PACKAGES OUTPUT" >&2; exit 2
}
case "$(uname -s):$(uname -m)" in
Linux:aarch64 | Darwin:arm64) ;;
*)
	echo "error: this bootstrap must run on ARM64 Linux or macOS" >&2; exit 1
	;;
esac
bootstrap=$(realpath "$1")
output=$(realpath -m "$2")

case "$(uname -s)" in
Darwin)
	target=$(rustc --print host-tuple)
	link_args=()
	;;
Linux)
	target=aarch64-unknown-linux-musl
	: "${MIR2LLVM_MUSL:?run this in the bootstrap dev shell}"
	link_args=(--musl "$MIR2LLVM_MUSL")
	;;
*)
	echo "error: unsupported host $(uname -s)" >&2
	exit 1
	;;
esac

cd "$(dirname "$0")/.."
pins=$(rattle/snek.sh pins)
eval "$pins"
commit=$RATTLE_COMMIT
if [ "$commit" = 3237c1496bb7566637d2bacf51c67d8c984d4e56 ]; then
	# That one can't build AnTT for another host. This fork commit adds the Darwin Mach-O static bootstrap and LC_UUID while keeping
	# AnTT and the compiler sources unchanged.
	commit=3956803f0f04276b4a9d2f5acd49ad5a40f0605e
fi
work=$(mktemp -d "${TMPDIR:-/tmp}/rattle-arm64.XXXXXX")
trap 'rm -rf "$work"' EXIT
git init -q "$work/source"
git -C "$work/source" fetch -q --depth 1 https://github.com/kixel-ai/rattle "$commit"
git -C "$work/source" checkout -q FETCH_HEAD
(cd "$work/source/rattle" && TARGET=$target bootstrap/build-static.sh "$bootstrap/antt.shims" "$work/libantt.a") >&2

cargo build --release -p mir2llvm --example hosted
# As 64 modules, whatever the host has, since their number changes the bytes.
libraries=("$work/libantt.a")
if [ "$(uname -s)" = Linux ]; then
	# Rust's standard library unwinds with this.
	unwind=$(rustc --print sysroot)/lib/rustlib/$target/lib/self-contained/libunwind.a
	libraries=("$work/libantt.a" "$unwind")
fi
"${CARGO_TARGET_DIR:-target}/release/examples/hosted" "${link_args[@]}" "$bootstrap/rattle.hosted.json" rattle::main \
	64 "$output" "${libraries[@]}"
llvm-strip --strip-debug "$output"
if [ "$(uname -s)" = Linux ]; then
	rattle/static.sh "$output"
fi
sha256sum "$output"
