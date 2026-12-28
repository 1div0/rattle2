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
	target=$(rustc --print host-tuple)
	link_args=()
	sysroot=$(rustc --print sysroot)
	cargo_home=$(realpath "${CARGO_HOME:-$HOME/.cargo}")
	darwin_remap=("--remap-path-prefix=$repo=/rattle2" "--remap-path-prefix=$cargo_home=/cargo" "--remap-path-prefix=$sysroot=/rust")
	;;
Linux)
	target=aarch64-unknown-linux-musl
	: "${MIR2LLVM_MUSL:?run this in the bootstrap dev shell}"
	link_args=(--musl "$MIR2LLVM_MUSL")
	darwin_remap=()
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
	# That one can't build AnTT for another host. Fork commit 3956803f0f04276b4a9d2f5acd49ad5a40f0605e adds the Darwin Mach-O
	# static bootstrap and LC_UUID, changes AnTT's build-id/cache identity, and differs under rattle/compiler and rattle/library.
	commit=3956803f0f04276b4a9d2f5acd49ad5a40f0605e
fi
case "$(uname -s)" in
Darwin) work=/private/tmp/rattle-arm64-source ;;
Linux) work=/tmp/rattle-arm64-source ;;
esac
if [ -e "$work" ]; then
	echo "error: bootstrap work directory already exists: $work" >&2
	exit 1
fi
mkdir "$work"
trap 'rm -rf "$work"' EXIT
git init -q "$work/source"
git -C "$work/source" fetch -q --depth 1 https://github.com/kixel-ai/rattle "$commit"
git -C "$work/source" checkout -q FETCH_HEAD

if [ "$(uname -s)" = Darwin ]; then
	# The fork's bootstrap script derives its Rust flags from bazel/rust.bzl. Add fixed path roots after that derivation so a
	# compiler made in another home or Nix store has the same bytes.
	darwin_remap=("--remap-path-prefix=$(realpath "$work/source")=/rattle" "${darwin_remap[@]}")
	printf '\nRUSTFLAGS+=" %s"\n' "${darwin_remap[*]}" >>"$work/source/rattle/bootstrap/steps.sh"
	export RUSTFLAGS="${RUSTFLAGS:-} ${darwin_remap[*]}"
fi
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
else
	set_deterministic_uuid "$output"
	codesign --force --sign - --identifier rattle-darwin --timestamp=none "$output" >/dev/null
	if LC_ALL=C grep -aqE '/(Users|nix/store)/' "$output"; then
		echo "error: the Darwin compiler contains a builder path" >&2
		exit 1
	fi
	if otool -L "$output" | awk 'NR > 1 && $1 !~ "^/usr/lib/" && $1 !~ "^/System/Library/" { found = 1 } END { exit found }'; then
		:
	else
		echo "error: the Darwin compiler links a non-system library" >&2
		exit 1
	fi
fi
sha256sum "$output"
