#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
# Direct JNI numbers are measured separately from rust2's table in README.md. The loop
# exercises a scalar leaf and a handle close, with the same JVM and CPU for both runs.
out=.tmp/ffi-kotlin/measure
rm -rf "$out"
mkdir -p "$out"
"${SNEK_BIN:-target/debug/snek}" ffi ffi --lang kotlin --out "$out"
nix develop .#llvm --command "${SNEK_BIN:-target/debug/snek}" c rattle2_moq_kt --level 3 --out "$out/lib"
nix develop .#kotlin --command kotlinc -J-Xmx2g "$out"/compileOnly/*.kt "$out"/kotlin/*.kt snek-ffi/kotlin/measure.kt -include-runtime -d "$out/measure.jar"
nix develop .#kotlin --command java -Xcheck:jni -Djava.library.path="$out/lib" -cp "$out/measure.jar" MeasureKt
