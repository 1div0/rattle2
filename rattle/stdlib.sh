#!/usr/bin/env bash
# stdlib.sh OUTPUT [COMPILER [SHA256]]
#
# Builds the bundle that `snek toolchain` downloads, from the pinned source: the compiler, the logic, and the standard
# library with its proofs. Two builds give the same bytes. OUTPUT is a .tar.zst file, which this replaces.
set -euo pipefail

[ $# -ge 1 ] && [ $# -le 3 ] || {
	echo "usage: $0 OUTPUT [COMPILER [SHA256]]" >&2; exit 2
}
output=$(realpath "$1")
cd "$(dirname "$0")/.."
pins=$(rattle/snek.sh pins)
eval "$pins"

# The normal bundle uses the compiler recorded in snek.toml. A bootstrap on a
# different host can pass its compiler and attested hash explicitly, without
# changing that x86-64 default pin.
compiler=${2:-$RATTLE_CACHE/src/rattle/build/rattle}
compiler=$(realpath "$compiler")
compiler_sha=${3:-$RATTLE_SHA256}

work=$(mktemp -d "$RATTLE_CACHE/work.XXXXXX")
trap 'rm -rf "$work"' EXIT
# Rattle's code writes to a copy.
cp -r "$RATTLE_CACHE/src" "$work/build"
rm -rf "$work/build/rattle/build"
mkdir -p "$work/build/rattle/build" "$work/bundle/stdlib"
cp "$compiler" "$work/bundle/stdlib/rattle"
sha256sum --check <<<"$compiler_sha  $work/bundle/stdlib/rattle"

# `mirtext` needs a source of the compiler that only AnTT can print, and building that takes as long as the proofs. Only
# the downloads need the network.
{
	rattle/sandbox.sh --build "$work/build" /ours/fetch.sh
	# shellcheck disable=SC2016 # The inner Bash expands it.
	rattle/sandbox.sh --offline --build "$work/build" bash -euo pipefail -c '
		source bootstrap/steps.sh
		build_antt --config profile.release.lto=false --config profile.release.codegen-units=16
		generate_sources'
} &
antt=$!
rattle/sandbox.sh --offline --bind "$work/bundle/stdlib" /stdlib python3 -I /ours/steps.py stdlib
wait "$antt"

# Every step starts without AnTT's cache, so nobody needs one. A file in both logics is stored once.
# shellcheck disable=SC2016 # The inner Bash expands it.
rattle/sandbox.sh --offline --build "$work/build" --bind "$work/bundle" /bundle bash -euo pipefail -c '
	cp build/compiler/backend/abi/tables/listings/src/lib.rt /bundle/stdlib/listings.rt
	cd /bundle
	rm -rf stdlib/crates/*.cache
	(cd stdlib/checked_logic && find . -type f -print0) | while IFS= read -r -d "" file; do
		if cmp -s "stdlib/checked_logic/$file" "stdlib/checked_linux_logic/$file"; then
			ln -f "stdlib/checked_logic/$file" "stdlib/checked_linux_logic/$file"
		fi
	done
	tar --create --sort=name --format=gnu --owner=0 --group=0 --numeric-owner --mode=u=rwX,go=rX --mtime=@0 stdlib' |
	zstd -3 -T0 -q -f -o "$output"
sha256sum "$output"
