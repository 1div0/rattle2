#!/usr/bin/env bash
# test.sh [replay | misuse | kept | consumer]
#
# Has `snek ffi` write the packages of `slab`, `moq_wire` and `kept` for Node and React Native, and LLVM make their addons of the functions that
# Rattle proved: those have to be in rattle/ as `snek ffi` writes them now, which a test in snek-ffi/tests/committed.rs compares. Then
# Node, Bun, Deno, and Hermes with the module of JSI:
# - make each call that Rattle's interpreter recorded, by the public API, and compare the answers (replay.mjs),
# - use all that wrongly (misuse.mjs), also on other threads,
# - borrow values of `kept` that borrow, end them in each order, and lose them to the collector (kept.mjs),
# - run consumer.ts, which `tsc --strict` compiles against each package, and against that of `snek js`, whose answer has to be the same.
#
# In Node, once, and in Hermes, AddressSanitizer looks at all that the libraries do, and at what is left once Hermes ended. With an
# argument, only that part of it runs.
set -euo pipefail

cd "$(dirname "$0")/../.."
mkdir -p .tmp
exec 9>.tmp/javascript-ffi.lock
flock 9
out=$PWD/.tmp/javascript-ffi
[ -n "${KEEP:-}" ] || trap 'rm -rf "$out"' EXIT
rm -rf "$out"
# The interpreter recorded calls of the first two.
crates=(slab moq_wire)
all=("${crates[@]}" kept)
own=$PWD/snek-ffi/javascript
mkdir -p "$out"/{node,asan,web,react-native}/node_modules "$out/log"

# Runs each of its arguments, a function, at once, and shows what one that fails wrote.
together() {
	local jobs=() failed=0 it i
	for it in "$@"; do
		$it >"$out/log/${it// /-}" 2>&1 &
		jobs+=($!)
	done
	for i in "${!jobs[@]}"; do
		wait "${jobs[$i]}" || {
			failed=1
			it=${*:i+1:1}
			echo "$it failed:" >&2
			tail -40 "$out/log/${it// /-}" >&2
		}
	done
	return "$failed"
}

package() {
	rattle/snek.sh ffi "$1" --lang node,react-native --out "$out/made/$1"
	cp -r "$out/made/$1/node" "$out/node/node_modules/$1"
	cp -r "$out/made/$1/node" "$out/asan/node_modules/$1"
	# Older presets of React Native's make each private field a plain property (`loose`), with a name of its own in each package. `run_node`
	# has them private.
	sed -Ei "s/#(item|own) in it/Object.hasOwn(it, '_\1_$1')/; s/#(item|own)\b/_\1_$1/g" "$out/asan/node_modules/$1/native.mjs"
	if grep -E '#[a-z]' "$out/asan/node_modules/$1/native.mjs"; then
		echo "a private field is left" >&2
		return 1
	fi
	cp -r "$out/made/$1/react-native" "$out/react-native/node_modules/$1"
	local to=(node asan) it
	# The web has no values that borrow.
	[ "$1" = kept ] || {
		rattle/snek.sh js "$1" --out "$out/web/node_modules/$1"
		to+=(web)
	}
	for it in "${to[@]}"; do
		echo '{ "type": "module", "exports": { ".": { "types": "./index.d.mts", "default": "./index.mjs" } } }' \
			>"$out/$it/node_modules/$1/package.json"
	done
}
library() {
	local made=$out/library/$1/$2
	shift 2
	nix develop .#llvm --command rattle/snek.sh c "$it" "$@" --out "$made"
}
native() {
	local it=$1_node
	library "$1" node --name "$1" --node
	library "$1" asan --name "$1" --node --sanitize --level 1
	library "$1" react-native --name "$1" --react-native --sanitize --level 1
	cp "$out/library/$1/node/$1.node" "$out/node/node_modules/$1/"
	cp "$out/library/$1/asan/$1.node" "$out/asan/node_modules/$1/"
}
engines() {
	nix build --no-link --print-out-paths "$PWD#hermes" "$PWD#deno" >"$out/engines"
	nix develop .#llvm --command clang -print-resource-dir >"$out/resources"
}
cases() {
	local it
	for it in "${crates[@]}"; do
		python3 -c 'import json, sys, tomllib
rs = tomllib.load(open(sys.argv[1], "rb"))["rs"]
print(json.dumps({sys.argv[2]: [it.rsplit("::", 1)[1] for it in rs["interpreted"]]}))' "rattle/$it/snek.toml" "$it"
	done | jq -s add >"$out/cases.json"
}
cases
together "package slab" "package moq_wire" "package kept"
together "native slab" "native moq_wire" "native kept" engines
{
	read -r hermes
	read -r deno
} <"$out/engines"
for it in node asan react-native; do
	cp "$out/cases.json" "$out/$it/"
	# Deno looks for `node_modules` only beside one of these.
	echo '{ "type": "module" }' >"$out/$it/package.json"
done
for it in "${crates[@]}"; do
	for to in node asan react-native; do ln -s "$PWD/rattle/$it/mir" "$out/$to/$it"; done
done

# Clang's, as the libraries are, whichever compiler the host has. It has to be there before a program allocates.
if [ "$(uname)" = Darwin ]; then
	runtime=$(<"$out/resources")/lib/darwin/libclang_rt.asan_osx_dynamic.dylib
	sanitized=(env "DYLD_INSERT_LIBRARIES=$runtime")
else
	runtime=$(<"$out/resources")/lib/linux/libclang_rt.asan-$(uname -m).so
	sanitized=(env "LD_PRELOAD=$runtime")
fi
test -f "$runtime"

# The same program for each, with only the package that it imports.
typed() {
	cp "$own/consumer.ts" "$out/$1/consumer.mts"
	(cd "$out/$1" && tsc --strict --target es2022 --lib es2022,esnext.disposable,dom --module nodenext --noUncheckedSideEffectImports \
		--exactOptionalPropertyTypes --noUncheckedIndexedAccess consumer.mts)
}
typed_kept() {
	cp "$own/kept.ts" "$out/$1/kept.mts"
	(cd "$out/$1" && tsc --noEmit --strict --target es2022 --lib es2022,esnext.disposable,dom --module nodenext --noUncheckedSideEffectImports \
		--exactOptionalPropertyTypes --noUncheckedIndexedAccess kept.mts)
}
host() {
	local flags=(-std=c++20 -g -O1 -Wall -Wextra -Werror) it
	for it in API API/jsi public include build/lib/config; do flags+=(-isystem "$hermes/$it"); done
	for it in "${all[@]}"; do flags+=(-I "$out/react-native/node_modules/$it/cpp" "$out/react-native/node_modules/$it/cpp/${it}_jsi.cpp"); done
	# Hermes has all of JSI in it. With a second one, a Mac takes the errors of each for others.
	c++ "${flags[@]}" "$own/host.cpp" "$out"/library/*/react-native/lib*.a -L"$hermes/build/lib" -lhermesvm \
		"$runtime" -Wl,-rpath,"$hermes/build/lib" -o "$out/host"
}
together "typed node" "typed web" "typed react-native" "typed_kept node" "typed_kept react-native" host
cp "$out/node/consumer.mjs" "$out/asan/"

# React Native's own part of the package, but for its registry.
mkdir -p "$out/react-native/node_modules/react-native"
echo '{ "type": "module", "exports": "./index.js" }' >"$out/react-native/node_modules/react-native/package.json"
echo 'export const TurboModuleRegistry = { getEnforcing: (name) => globalThis.modules[name] };' \
	>"$out/react-native/node_modules/react-native/index.js"
for it in "${all[@]}"; do
	# Only this test looks into the packages.
	jq 'del(.exports)' "$out/react-native/node_modules/$it/package.json" >"$out/package.json"
	mv "$out/package.json" "$out/react-native/node_modules/$it/package.json"
done
cp "$own"/{hermes,react-native,suite,misuse,kept,replay}.mjs "$out/react-native/"
sed -i 's|"../../mir2wasmgc/|"'"$PWD"'/mir2wasmgc/|' "$out/react-native/replay.mjs"
(cd "$out/react-native" && bun build hermes.mjs --target=browser --format=iife --outfile="$out/hermes.js") >"$out/log/bundle"

# What Node and its own libraries leak is not at issue.
run_node() { node --expose-gc "$own/engine.mjs" "$out/node" "$@"; }
run_asan() { "${sanitized[@]}" ASAN_OPTIONS=detect_leaks=0 node --expose-gc "$own/engine.mjs" "$out/asan" "$@"; }
run_bun() { bun "$own/engine.mjs" "$out/node" "$@"; }
run_deno() { "$deno/bin/deno" run -A --node-modules-dir=manual --v8-flags=--expose-gc "$own/engine.mjs" "$out/node" "$@"; }
run_hermes() { "${sanitized[@]}" ASAN_OPTIONS=detect_leaks=1 "$out/host" "$out/hermes.js" "$out/react-native" "$@"; }
run_web() {
	node --input-type=module -e "const { run } = await import('$out/web/consumer.mjs'); console.log('consumer: ' + await run());"
}
runs=()
for it in node asan bun deno hermes; do runs+=("run_$it $*"); done
runs=("${runs[@]% }" run_web)
together "${runs[@]}"
for it in "${runs[@]}"; do
	echo "== ${it#run_}"
	cat "$out/log/${it// /-}"
done
# Whichever package it is, the program says the same.
answers=$(grep -h '^consumer' "$out"/log/run_* | sort -u)
[ -n "${1:-}" ] && [ "$1" != consumer ] || [ "$(wc -l <<<"$answers")" = 1 ]
