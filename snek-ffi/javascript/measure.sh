#!/usr/bin/env bash
# Measure calls and copies through the native and WebAssembly snek packages.
set -euo pipefail

cd "$(dirname "$0")/../.."
mkdir -p .tmp
exec 9>.tmp/javascript-measure.lock
flock 9
out=$PWD/.tmp/javascript-measure
[ -n "${KEEP:-}" ] || trap 'rm -rf "$out"' EXIT
rm -rf "$out"
own=$PWD/snek-ffi/javascript
mkdir -p "$out"/{node,web}/node_modules

package() {
	local to=$out/node/node_modules/$1
	rattle/snek.sh ffi "$1" --lang node --out "$out/made/$1"
	cp -r "$out/made/$1/node" "$to"
	nix develop .#llvm --command rattle/snek.sh c "$1_node" --name "$1" --node --out "$out/library/$1"
	cp "$out/library/$1/$1.node" "$to/"
	rattle/snek.sh js "$1" --out "$out/web/node_modules/$1"
}

{
	jobs=()
	for it in slab moq_wire; do
		package "$it" &
		jobs+=($!)
	done
	for it in "${jobs[@]}"; do wait "$it"; done
	cc -O1 -fno-builtin -shared -fPIC ffi/copies.c -o "$out/copies.so"
	cc -shared -fPIC -isystem "$(node -p 'process.config.variables.node_prefix')/include/node" "$own/measure.c" -o "$out/counter.node"
} >&2

echo "| Bytes of the addon | \`snek ffi\` |"
echo "|---|---:|"
for it in slab moq_wire; do
	echo "| \`$it\` | $(stat -c %s "$out/node/node_modules/$it/$it.node") |"
done
echo
packages=("$out/node" "$out/web")
LD_PRELOAD=$out/copies.so node "$own/measure.mjs" count "${packages[@]}" "$out/counter.node"
echo
node "$own/measure.mjs" time "${packages[@]}"
