#!/usr/bin/env bash
# The Kotlin shell supplies the JDK and coroutines. Only the ART recipe opens the Android shell.
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p .tmp
out=$(mktemp -d "$PWD/.tmp/kotlin.XXXXXX")
trap 'rm -rf "$out"' EXIT
target=()
extension=so
if [ "${1:-}" = android ]; then
	target=(--target android-x64)
	shift
elif [ "$(uname)" = Darwin ]; then
	extension=dylib
fi
names=("$@")
if [ "${#names[@]}" = 0 ]; then names=(slab moq_auth moq_wire moq_track gates rattle2_moq); fi
sources=()
tests=()
for name in "${names[@]}"; do
	case $name in
	gates) given=snek-ffi/kotlin/gates ;;
	rattle2_moq) given=ffi ;;
	*) given=rattle/$name ;;
	esac
	made=$out/$name
	"$SNEK_BIN" ffi "${given#rattle/}" --lang kotlin --check --out "$made" >/dev/null
	nix develop .#llvm --command "$SNEK_BIN" c "${name}_kt" "${target[@]}" --out "$made/lib" --level 1 >"$made/build.log" 2>&1 || {
		cat "$made/build.log" >&2
		exit 1
	}
	if [ "${#target[@]}" != 0 ]; then
		cp "$made/lib/android-x64/lib${name}_kt.$extension" "$out/"
	else
		cp "$made/lib/lib${name}_kt.$extension" "$out/"
	fi
	sources+=("$made"/kotlin/*.kt)
	case $name in
	gates)
		sources+=(snek-ffi/kotlin/race.kt)
		tests+=(org.kixel.rattle.gates.RaceKt)
		;;
	*)
		if [ "$name" = moq_track ]; then
			sources+=(snek-ffi/kotlin/ReadersTest.kt)
			tests+=(org.kixel.rattle.moq_track.ReadersTestKt)
		fi
		"$SNEK_FFI_REPLAY" kotlin "$given" >"$made/Replay.kt"
		# Give each replay its own package so ART can run all of them from one dex.
		{
			echo "package replay.$name"
			cat "$made/Replay.kt"
		} >"$made/Check.kt"
		sources+=("$made/Check.kt")
		tests+=("replay.$name.CheckKt")
		;;
	esac
done
kotlinc "$made"/compileOnly/FastNative.kt -d "$out/annotations.jar"
kotlinc -J-Xmx3g -nowarn -cp "$out/annotations.jar:$COROUTINES" "${sources[@]}" -d "$out/tests.jar"
if [ -d "$out/slab" ]; then
	javac --release 17 -cp "$out/tests.jar:$KOTLIN_STDLIB" -d "$out" snek-ffi/kotlin/Caller.java
	jar uf "$out/tests.jar" -C "$out" Caller.class
	tests+=(Caller)
fi
if [ "${#target[@]}" != 0 ]; then
	nix develop .#android --command snek-ffi/kotlin/android.sh "$out" "${tests[@]}"
else
	for test in "${tests[@]}"; do
		java -Xcheck:jni -Djava.library.path="$out" -cp "$out/tests.jar:$KOTLIN_STDLIB:$COROUTINES" "$test"
	done
fi
