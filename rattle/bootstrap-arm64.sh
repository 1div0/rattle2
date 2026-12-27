#!/usr/bin/env bash
# bootstrap-arm64.sh MIR_JSON ANTT_SHIMS OUTPUT [RATTLE_SOURCE]
#
# Builds the unverified, native ARM64 compiler from a hosted MIR package. The
# MIR package is produced by bootstrap/export-compiler-mir.sh and the hosted
# JSON wrapper by rattle/hosted_mir. Keeping those inputs explicit makes the
# self-hosting and cross-architecture parity checks reproducible.
set -euo pipefail

[ $# -ge 3 ] && [ $# -le 4 ] || {
	echo "usage: $0 MIR_JSON ANTT_SHIMS OUTPUT [RATTLE_SOURCE]" >&2
	exit 2
}
[ "$(uname -m)" = aarch64 ] || {
	echo "error: this bootstrap must run on aarch64" >&2; exit 1
}

mir=$(realpath "$1")
shims=$(realpath "$2")
output=$(realpath "$3")
rattle=${4:-${RATTLE_SOURCE:-$HOME/work/rattle}}
[ -f "$mir" ] || {
	echo "error: no hosted MIR package $mir" >&2; exit 1
}
[ -f "$shims" ] || {
	echo "error: no Rust shim source $shims" >&2; exit 1
}
[ -d "$rattle/rattle" ] || {
	echo "error: no Rattle source at $rattle" >&2; exit 1
}

repo=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/rattle-arm64.XXXXXX")
trap 'rm -rf "$work"' EXIT
static=$work/libantt.a

# The fork's script uses stable Rust and the host target. It intentionally does
# not use the x86-64 bootstrap memory shim.
(cd "$rattle/rattle" && TARGET=aarch64-unknown-linux-gnu bootstrap/build-static.sh "$shims" "$static")

cargo build --manifest-path "$repo/Cargo.toml" -p mir2llvm --example hosted
driver=${CARGO_TARGET_DIR:-$repo/target}/debug/examples/hosted
[ -x "$driver" ] || {
	echo "error: cargo did not build $driver" >&2; exit 1
}
jobs=${JOBS:-$(nproc)}
mkdir -p "$work/objects"
"$driver" \
	--mir "$mir" --main rattle::main --objects "$work/objects" --antt "$static" \
	--output "$output" --jobs "$jobs" --level "${LEVEL:-2}"

sha256sum "$output"
echo "$output was built from $mir with $jobs parallel LLVM codegen units" >&2
