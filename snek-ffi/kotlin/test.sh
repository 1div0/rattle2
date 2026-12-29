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
if [ "${#names[@]}" = 0 ]; then names=(slab moq_auth moq_wire moq_track gates snek_moq); fi

build() {
	local name=$1 given made=$out/$1
	mkdir "$made"
	case $name in
	gates) given=snek-ffi/kotlin/gates ;;
	snek_moq) given=ffi ;;
	*) given=rattle/$name ;;
	esac
	"$SNEK_BIN" ffi "${given#rattle/}" --lang kotlin --check --out "$made" >/dev/null
	nix/with-llvm.sh "$SNEK_BIN" c "${name}_kt" "${target[@]}" --out "$made/lib" --level 1
	if [ "${#target[@]}" != 0 ]; then
		cp "$made/lib/android-x64/lib${name}_kt.$extension" "$out/"
	else
		cp "$made/lib/lib${name}_kt.$extension" "$out/"
	fi
	if [ "$name" != gates ]; then
		# Give each replay its own package so ART can run all of them from one dex.
		{
			echo "package replay.$name"
			"$SNEK_FFI_REPLAY" kotlin "$given"
		} >"$made/Check.kt"
	fi
}

together() {
	local command=$1 name i failed=0 jobs=()
	shift
	for name in "$@"; do
		"$command" "$name" >"$out/${#jobs[@]}.log" 2>&1 &
		jobs+=($!)
	done
	for i in "${!jobs[@]}"; do
		name=${*:i+1:1}
		wait "${jobs[$i]}" || {
			echo "$command $name failed" >&2
			failed=1
		}
		cat "$out/$i.log"
	done
	return "$failed"
}

together build "${names[@]}"
sources=()
tests=()
for name in "${names[@]}"; do
	made=$out/$name
	sources+=("$made"/kotlin/*.kt)
	case $name in
	gates)
		sources+=(snek-ffi/kotlin/{race,views}.kt)
		tests+=(org.kixel.rattle.gates.{RaceKt,ViewsKt})
		;;
	*)
		if [ "$name" = moq_track ]; then
			sources+=(snek-ffi/kotlin/ReadersTest.kt)
			tests+=(org.kixel.rattle.moq_track.ReadersTestKt)
		fi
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
	check() {
		java -Xcheck:jni -Djava.library.path="$out" -cp "$out/tests.jar:$KOTLIN_STDLIB:$COROUTINES" "$1"
	}
	together check "${tests[@]}"
fi
