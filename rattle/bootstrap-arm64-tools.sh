#!/usr/bin/env bash
# bootstrap-arm64-tools.sh BOOTSTRAP_STDLIB OUTPUT [LIBRARY...]
#
# Compile the five unproved tools from the x86-64 bundle's hosted MIR on ARM64.
# No executable from the bootstrap directory runs here.
set -euo pipefail

[ $# -ge 2 ] || {
	echo "usage: $0 BOOTSTRAP_STDLIB OUTPUT [LIBRARY...]" >&2
	exit 2
}
[ "$(uname -m)" = aarch64 ] || {
	echo "error: this bootstrap must run on aarch64" >&2
	exit 1
}

bootstrap=$(realpath "$1")
output=$(realpath -m "$2")
shift 2
tools=(join hosted_mir mirtext interpret lines)
mkdir -p "$output"
for name in "${tools[@]}"; do
	cp "$bootstrap/$name.hosted.json" "$output/"
done

repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"
cargo build --manifest-path "$repo/Cargo.toml" -p mir2llvm --example hosted
driver=${CARGO_TARGET_DIR:-$repo/target}/debug/examples/hosted
[ -x "$driver" ] || {
	echo "error: cargo did not build $driver" >&2
	exit 1
}
jobs=${JOBS:-$(nproc)}
for tool in "${tools[@]}"; do
	"$driver" "$output/$tool.hosted.json" "$tool::main" "$jobs" "$output/$tool" "$@"
	readelf -h "$output/$tool" | grep -q 'Machine:.*AArch64' || {
		echo "error: $output/$tool is not an AArch64 executable" >&2
		exit 1
	}
done
sha256sum "$output"/{join,hosted_mir,mirtext,interpret,lines}
