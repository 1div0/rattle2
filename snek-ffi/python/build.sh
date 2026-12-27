#!/usr/bin/env bash
# build.sh OUT ABI LIBRARY...
#
# Has `snek ffi` write the Python package of each library, a crate in rattle/ or `ffi`, and LLVM make the extension of each for ABI,
# `abi3` or `abi3t`, of the functions that Rattle proved: those have to be in rattle/ as `snek ffi` writes them now, which a test in
# snek-ffi/tests/committed.rs compares. OUT is then a folder for PYTHONPATH. With SANITIZE=1,
# AddressSanitizer looks at all that they do. LEVEL is how far LLVM optimizes them, 3 unless it is set. With TARGET=windows-x64, or another
# target of `snek c`, they are for that system: copy OUT there, with what its links lead to.
set -euo pipefail

out=$(realpath "$1") abi=$2
shift 2
cd "$(dirname "$0")/../.."
flags=(--level "${LEVEL:-3}")
[ -z "${SANITIZE:-}" ] || flags+=(--sanitize)
case "${TARGET:-$(uname)}" in
windows-*) before='' extension=pyd native=_native.pyd ;;
Darwin | mac-*) before=lib extension=dylib native=_native.$abi.so ;;
*) before=lib extension=so native=_native.$abi.so ;;
esac
[ -z "${TARGET:-}" ] || flags+=(--target "$TARGET")

build() {
	local given=$1 name=$1 package made
	[ "$given" != ffi ] || name=rattle2_moq
	made=$out/made/$name
	mkdir -p "$made"
	rattle/snek.sh ffi "$given" --lang python --out "$made" >/dev/null
	package=$made/python/$name
	nix develop .#llvm --command rattle/snek.sh c "${name}_py" --python "$abi" "${flags[@]}" --out "$made/library" >"$made/log" 2>&1 || {
		cat "$made/log" >&2
		return 1
	}
	# `snek c` has a folder for each target that it is given.
	cp "$made/library${TARGET:+/$TARGET}/$before${name}_py.$extension" "$package/$native"
	ln -sfn "made/$name/python/$name" "$out/$name"
}
jobs=() failed=0
for it in "$@"; do
	build "$it" &
	jobs+=($!)
done
for job in "${jobs[@]}"; do wait "$job" || failed=1; done
exit "$failed"
