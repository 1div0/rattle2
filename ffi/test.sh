#!/usr/bin/env bash
# test.sh [typescript | python]...
#
# Compares the package that `snek js` writes for `snek-moq`, and the Python
# package that `snek ffi` writes for the library in library.toml, with Rattle's
# recorded calls. For C, C++ and Go, snek-ffi/libraries.sh calls that library.
#
# With arguments, it builds and runs only those of the two.
set -euo pipefail

known=(typescript python)
for it in "$@"; do
	[[ " ${known[*]} " = *" $it "* ]] || { echo "there is no \`$it\`, only ${known[*]}" >&2 && exit 2; }
done
languages=("$@")
[ $# != 0 ] || languages=("${known[@]}")

cd "$(dirname "$0")/.."
mkdir -p .tmp
# Always the same folder, which one run uses at a time and starts empty. To Cargo, the same crate elsewhere is another one.
exec 9>.tmp/ffi.lock
flock 9
out=$PWD/.tmp/ffi
trap 'rm -rf "$out"' EXIT
rm -rf "$out"
mkdir "$out"

cargo run --locked --release -p snek-moq --example vectors -- rattle/moq_wire/mir/cases.txt >"$out/vectors.jsonl"

# The loop below calls these two.
# shellcheck disable=SC2329
typescript() {
	rattle/snek.sh js ffi --out "$out/web"
	tsc --noEmit --strict --module nodenext --target esnext --skipLibCheck snek-ffi/javascript/snek-moq/test.ts
	node --experimental-strip-types --disable-warning=ExperimentalWarning \
		snek-ffi/javascript/snek-moq/test.ts "$out/web"
}
# shellcheck disable=SC2329
python() {
	mkdir -p "$out/python"
	LEVEL=1 snek-ffi/python/build.sh "$out/python" abi3 ffi
	PYTHONPATH=$out/python python3 ffi/test.py "$out/vectors.jsonl"
}
# Each says what it finds, whatever the others do.
jobs=()
for language in "${languages[@]}"; do
	"$language" &
	jobs+=($!)
done
failed=0
for job in "${jobs[@]}"; do wait "$job" || failed=1; done
exit "$failed"
