#!/usr/bin/env bash
# packages.sh OUTPUT
#
# Writes what an ARM64 bundle is bootstrapped from to this folder: the MIR of the pinned compiler and of our tools, as packages for
# `mir2llvm`, the source of the compiler's Rust shims, and the hashes of the tools' sources. No proof covers any of it. It takes the
# pinned bundle of this host, and every host gives the same bytes.
set -euo pipefail

[ $# = 1 ] || {
	echo "usage: $0 OUTPUT" >&2; exit 2
}
mkdir -p "$1"
output=$(realpath "$1")
cd "$(dirname "$0")/.."
rattle/snek.sh toolchain
pins=$(rattle/snek.sh pins)
eval "$pins"

work=$(mktemp -d "$RATTLE_CACHE/work.XXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir "$work"/{tools,export}
if [ -e "$STDLIB/hosted_mir" ]; then
	cp "$STDLIB"/{join,hosted_mir} "$work/tools"
else
	rattle/sandbox.sh --offline --empty-home --ro-bind "$STDLIB" /stdlib --bind "$work/tools" /proofs bash -euo pipefail -c '
		python3 -I /ours/hosted/make.py
		python3 -I -c "import sys; sys.path.insert(0, \"/ours\"); import steps; steps.make_on_compiler(\"join\", \"/ours/corpus/join/src/main.rt\")"'
fi
rattle/sandbox.sh --offline --empty-home --ro-bind "$STDLIB" /stdlib --ro-bind "$work/tools" /tools --bind "$work/export" /export \
	--bind "$output" /out python3 -I /ours/hosted/compiler.py
rattle/helpers.sh >"$output/helpers.sha256"
(cd "$output" && sha256sum ./*)
