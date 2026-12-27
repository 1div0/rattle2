#!/usr/bin/env bash
# measure.sh
#
# Measures calls and copies of a payload through what `snek ffi` writes for Node, through rust2's Node binding and through the WebAssembly
# of `snek js`, in one process and in turn, and the size of each addon. Nothing here fails on a number.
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

# rust2's binding of these of our crates, in its own folder: all that `rattle2-moq` has of them.
theirs() {
	local name=$1 repo=$PWD it
	shift
	mkdir -p "$out/$name/src"
	{
		printf '[package]\nname = "rattle2-moq"\nversion = "0.0.0"\nedition = "2024"\n\n[dependencies]\n'
		for it in "$@"; do echo "$it = { path = \"$repo/generated/$it\" }"; done
		printf '\n[workspace]\n'
	} >"$out/$name/Cargo.toml"
	for it in "$@"; do awk -v from="pub use $it::" 'index($0, from) == 1 { on = 1 } on { print } /;/ { on = 0 }' ffi/src/lib.rs; done >"$out/$name/src/lib.rs"
	test -s "$out/$name/src/lib.rs"
	cp Cargo.lock "$out/$name/"
	rust2-ffi --out "$out/$name/ffi" --manifest-path "$out/$name/Cargo.toml" --target "$host"
	# As ffi/measure.sh builds the .wasm.
	CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_STRIP=symbols \
		cargo build --release --manifest-path "$out/$name/ffi/Cargo.toml" --target-dir "$out/$name/target" --features node
	cp "$out/$name/target/release/librattle2_moq.so" "$out/$name/ffi/node/rattle2_moq.node"
}

{
	host=$(rustc -vV | sed -n 's/^host: //p')
	jobs=()
	for it in slab moq_wire; do
		package "$it" &
		jobs+=($!)
		theirs "rust2-$it" "$it" &
		jobs+=($!)
	done
	theirs rust2 moq_wire slab &
	jobs+=($!)
	for it in "${jobs[@]}"; do wait "$it"; done
	rust2-ffi --std "$out/std"
	mkdir -p "$out/rust2/node_modules/@rust2"
	mv "$out/std/web" "$out/rust2/node_modules/@rust2/std"
	cc -O1 -fno-builtin -shared -fPIC ffi/copies.c -o "$out/copies.so"
	cc -shared -fPIC -isystem "$(node -p 'process.config.variables.node_prefix')/include/node" "$own/measure.c" -o "$out/counter.node"
} >&2

echo "| Bytes of the addon | rust2 | \`snek ffi\` |"
echo "|---|---:|---:|"
for it in slab moq_wire; do
	echo "| \`$it\` | $(stat -c %s "$out/rust2-$it/ffi/node/rattle2_moq.node") | $(stat -c %s "$out/node/node_modules/$it/$it.node") |"
done
echo
packages=("$out/node" "$out/web" "$out/rust2/ffi/node")
LD_PRELOAD=$out/copies.so node "$own/measure.mjs" count "${packages[@]}" "$out/counter.node"
echo
node "$own/measure.mjs" time "${packages[@]}"
