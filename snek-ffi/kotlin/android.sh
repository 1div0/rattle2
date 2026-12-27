#!/usr/bin/env bash
# D8 and ART from the same API 36 SDK as mir2llvm's 16 KiB-page emulator.
set -euo pipefail
out=$1
shift
mkdir "$out/device"
cp "$out"/*.so "$out/device"
d8=("$ANDROID_HOME"/build-tools/*/d8)
"${d8[0]}" --min-api 36 --lib "$ANDROID_HOME/platforms/android-36/android.jar" \
	--output "$out/device/tests.zip" "$out/tests.jar" "$COROUTINES" "$KOTLIN_STDLIB"
{
	echo 'set -eu'
	printf "export LD_LIBRARY_PATH=\"\$PWD\"\n"
	for test in "$@"; do
		printf "dalvikvm -Xcheck:jni -Djava.library.path=\"\$PWD\" -cp tests.zip %s\n" "$test"
	done
} >"$out/device/run.sh"
bash mir2llvm/tests/programs/emulator.sh "$out/device"
