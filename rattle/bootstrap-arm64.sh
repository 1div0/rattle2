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
if [ "$commit" = 3237c1496bb7566637d2bacf51c67d8c984d4e56 ]; then
	# That one can't build AnTT for another host. This is the first commit of our fork that can. It has the same AnTT and compiler,
	# and changes only files in rattle/bootstrap.
	commit=5991bed5f8ea7dbf5cb5dea052c291dd6ac75ae9
fi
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
