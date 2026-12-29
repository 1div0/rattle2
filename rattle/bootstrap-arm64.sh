#!/usr/bin/env bash
# bootstrap-arm64.sh PACKAGES OUTPUT
#
# Builds the native ARM64 compiler, which no proof covers, as one static executable that needs no library or loader of the host.
# PACKAGES is the folder that `packages.sh` wrote, of which this reads `rattle.hosted.json` and `antt.shims`.
# Run it in `nix develop .#bootstrap`, inside the general shell.
set -euo pipefail

[ $# = 2 ] || {
	echo "usage: $0 PACKAGES OUTPUT" >&2; exit 2
}
[ "$(uname -m)" = aarch64 ] || {
	echo "error: this bootstrap must run on aarch64" >&2; exit 1
}
bootstrap=$(realpath "$1")
output=$(realpath -m "$2")
: "${MIR2LLVM_MUSL:?run this in the bootstrap dev shell}"

cd "$(dirname "$0")/.."
pins=$(rattle/snek.sh pins)
eval "$pins"
commit=$RATTLE_COMMIT
case "$commit" in
3237c1496bb7566637d2bacf51c67d8c984d4e56 | 02de178b9799f273b1f11f84d6f565fd8d326263)
	# These pins cannot build AnTT for another host. This later fork revision keeps their
	# compiler and AnTT sources and adds only the static ARM64 bootstrap.
	commit=61b15ed3e521d7670b9c33e7bc1008ba34b0bf8d
	;;
esac
work=$(mktemp -d "${TMPDIR:-/tmp}/rattle-arm64.XXXXXX")
trap 'rm -rf "$work"' EXIT
git init -q "$work/source"
git -C "$work/source" fetch -q --depth 1 https://github.com/kixel-ai/rattle "$commit"
git -C "$work/source" checkout -q FETCH_HEAD
target=aarch64-unknown-linux-musl
(cd "$work/source/rattle" && TARGET=$target bootstrap/build-static.sh "$bootstrap/antt.shims" "$work/libantt.a") >&2

cargo build --release -p mir2llvm --example hosted
# Rust's standard library unwinds with this.
unwind=$(rustc --print sysroot)/lib/rustlib/$target/lib/self-contained/libunwind.a
# As 64 modules, whatever the host has, since their number changes the bytes.
"${CARGO_TARGET_DIR:-target}/release/examples/hosted" --musl "$MIR2LLVM_MUSL" --lto none "$bootstrap/rattle.hosted.json" rattle::main \
	64 "$output" "$work/libantt.a" "$unwind"
llvm-strip --strip-debug "$output"
rattle/static.sh "$output"
sha256sum "$output"
