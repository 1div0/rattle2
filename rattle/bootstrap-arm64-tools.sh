#!/usr/bin/env bash
# bootstrap-arm64-tools.sh PACKAGES OUTPUT
#
# Compiles the five unproved tools from the MIR that `packages.sh` wrote on ARM64, each as one static executable, and keeps that MIR
# beside them. It runs in the same shell as bootstrap-arm64.sh.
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
mkdir -p "$output"
cargo build --release -p mir2llvm --example hosted
for tool in join hosted_mir mirtext interpret lines; do
	cp "$bootstrap/$tool.hosted.json" "$output/"
	"${CARGO_TARGET_DIR:-target}/release/examples/hosted" --musl "$MIR2LLVM_MUSL" --lto none "$output/$tool.hosted.json" "$tool::main" \
		64 "$output/$tool"
	llvm-strip --strip-debug "$output/$tool"
	rattle/static.sh "$output/$tool"
	sha256sum "$output/$tool"
done
