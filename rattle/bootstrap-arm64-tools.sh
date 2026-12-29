#!/usr/bin/env bash
# bootstrap-arm64-tools.sh PACKAGES OUTPUT
#
# Compiles the five unproved tools from the MIR that `packages.sh` wrote on ARM64, each as a native executable, and keeps that MIR
# beside them. It runs in the same shell as bootstrap-arm64.sh.
set -euo pipefail

[ $# = 2 ] || {
	echo "usage: $0 PACKAGES OUTPUT" >&2; exit 2
}
case "$(uname -s):$(uname -m)" in
Linux:aarch64 | Darwin:arm64) ;;
*)
	echo "error: this bootstrap must run on ARM64 Linux or ARM64 macOS" >&2; exit 1
	;;
esac
bootstrap=$(realpath "$1")
output=$(realpath -m "$2")
repo=$(realpath "$(dirname "$0")/..")

set_deterministic_uuid() {
	local file=$1
	python3 - "$file" <<'PY'
import hashlib
import struct
import sys

path = sys.argv[1]
data = bytearray(open(path, "rb").read())
if data[:4] != b"\xcf\xfa\xed\xfe":
    raise SystemExit(f"error: {path} is not a little-endian 64-bit Mach-O")
ncmds = struct.unpack_from("<I", data, 16)[0]
offset = 32
for _ in range(ncmds):
    if offset + 8 > len(data):
        raise SystemExit(f"error: {path} has a truncated Mach-O load command")
    command, size = struct.unpack_from("<II", data, offset)
    if size < 8 or offset + size > len(data):
        raise SystemExit(f"error: {path} has an invalid Mach-O load command")
    if command == 0x1b:
        if size < 24:
            raise SystemExit(f"error: {path} has a short LC_UUID command")
        uuid_offset = offset + 8
        data[uuid_offset:uuid_offset + 16] = b"\0" * 16
        uuid = bytearray(hashlib.sha256(data).digest()[:16])
        uuid[6] = (uuid[6] & 0x0f) | 0x40
        uuid[8] = (uuid[8] & 0x3f) | 0x80
        data[uuid_offset:uuid_offset + 16] = uuid
        open(path, "wb").write(data)
        break
    offset += size
else:
    raise SystemExit(f"error: {path} has no LC_UUID command")
PY
}

case "$(uname -s)" in
Darwin)
	link_args=()
	sysroot=$(rustc --print sysroot)
	cargo_home=$(realpath "${CARGO_HOME:-$HOME/.cargo}")
	export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$repo=/rattle2 --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$sysroot=/rust"
	;;
Linux)
	: "${MIR2LLVM_MUSL:?run this in the bootstrap dev shell}"
	link_args=(--musl "$MIR2LLVM_MUSL")
	;;
*)
	echo "error: unsupported host $(uname -s)" >&2; exit 1
	;;
esac

cd "$(dirname "$0")/.."
mkdir -p "$output"
cargo build --release -p mir2llvm --example hosted
for tool in join hosted_mir mirtext interpret lines; do
	cp "$bootstrap/$tool.hosted.json" "$output/"
	"${CARGO_TARGET_DIR:-target}/release/examples/hosted" --musl "$MIR2LLVM_MUSL" --lto none "$output/$tool.hosted.json" "$tool::main" \
		64 "$output/$tool"
	llvm-strip --strip-debug "$output/$tool"
	if [ "$(uname -s)" = Linux ]; then
		rattle/static.sh "$output/$tool"
	else
		set_deterministic_uuid "$output/$tool"
		codesign --force --sign - --identifier "rattle-$tool" --timestamp=none "$output/$tool" >/dev/null
		if LC_ALL=C grep -aqE '/(Users|nix/store)/' "$output/$tool"; then
			echo "error: the Darwin tool contains a builder path: $tool" >&2
			exit 1
		fi
		if otool -L "$output/$tool" | awk 'NR > 1 && $1 !~ "^/usr/lib/" && $1 !~ "^/System/Library/" { found = 1 } END { exit found }'; then
			:
		else
			echo "error: the Darwin tool links a non-system library: $tool" >&2
			exit 1
		fi
	fi
	sha256sum "$output/$tool"
done
