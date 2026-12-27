#!/usr/bin/env bash
# bootstrap-arm64-tools.sh MIRTEXT_JSON INTERPRET_JSON LINES_JSON OUTPUT [LIBRARY...]
#
# Builds the unproved native ARM64 helper programs from hosted MIR packages.
# The packages are produced by the pinned Rattle compiler and are deliberately
# explicit inputs, so this script never silently translates an unsupported
# package or uses an x86 executable on ARM. OUTPUT receives the three binaries.
set -euo pipefail

[ $# -ge 4 ] || {
	echo "usage: $0 MIRTEXT_JSON INTERPRET_JSON LINES_JSON OUTPUT [LIBRARY...]" >&2
	exit 2
}
[ "$(uname -m)" = aarch64 ] || {
	echo "error: this bootstrap must run on aarch64" >&2
	exit 1
}

mirtext=$(realpath "$1")
interpret=$(realpath "$2")
lines=$(realpath "$3")
output=$(realpath -m "$4")
for package in "$mirtext" "$interpret" "$lines"; do
	[ -f "$package" ] || {
		echo "error: no hosted MIR package $package" >&2
		exit 1
	}
done
mkdir -p "$output"

repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"
cargo build --manifest-path "$repo/Cargo.toml" -p mir2llvm --example hosted
driver=${CARGO_TARGET_DIR:-$repo/target}/debug/examples/hosted
[ -x "$driver" ] || {
	echo "error: cargo did not build $driver" >&2
	exit 1
}
jobs=${JOBS:-$(nproc)}
build() {
	local name=$1 package=$2
	"$driver" "$package" "$name::main" "$jobs" "$output/$name" "${@:3}"
}
build mirtext "$mirtext" "${@:5}"
build interpret "$interpret" "${@:5}"
build lines "$lines" "${@:5}"
for tool in mirtext interpret lines; do
	readelf -h "$output/$tool" | grep -q 'Machine:.*AArch64' || {
		echo "error: $output/$tool is not an AArch64 executable" >&2
		exit 1
	}
done
sha256sum "$output"/{mirtext,interpret,lines}
