#!/usr/bin/env bash
# stdlib.sh OUTPUT
#
# Builds the bundle that `snek toolchain` downloads, from the pinned source: the compiler, the logic, and the standard
# library with its proofs. Two builds give the same bytes. OUTPUT is a .tar.zst file, which this replaces.
set -euo pipefail

output=$(realpath "$1")
cd "$(dirname "$0")/.."
pins=$(rattle/snek.sh pins)
eval "$pins"

work=$(mktemp -d "$RATTLE_CACHE/work.XXXXXX")
trap 'rm -rf "$work"' EXIT
# Rattle's code writes to a copy.
cp -r "$RATTLE_CACHE/src" "$work/build"
rm -rf "$work/build/rattle/build"
mkdir -p "$work/build/rattle/build" "$work/bundle/stdlib"
cp "$RATTLE_CACHE/src/rattle/build/rattle" "$work/bundle/stdlib/rattle"
sha256sum --check <<<"$RATTLE_SHA256  $work/bundle/stdlib/rattle"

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

# Hosted targets use these helpers directly. Build them once into the bundle, then attest the
# exact source trees below so ordinary hosted printing needs no LLVM tools.
mkdir -p "$work/helpers"
for helper in mirtext interpret; do
	rattle/sandbox.sh --offline --bind "$work/bundle/stdlib" /stdlib --bind "$work/helpers" /proofs \
		python3 -I /ours/steps.py "$helper"
done
rattle/sandbox.sh --offline --build "$work/build" --bind "$work/bundle/stdlib" /stdlib --bind "$work/helpers" /proofs \
	python3 -I /ours/lines/make.py
cp "$work/helpers/"{mirtext,interpret,lines} "$work/bundle/stdlib/"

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
	# Hosted helper binaries are usable on another host only when their source tree is unchanged.
	# Keep the source hash beside the bundle so snek can reject a stale helper before executing it.
	: >stdlib/helpers.sha256
	for helper in mirtext interpret lines; do
		if [ -f "stdlib/$helper" ]; then
			cd /rattle
			files=$(find "rattle/$helper/src" -type f -print)
			case "$helper" in
			interpret) files=$(printf "%s\n%s" "$files" rattle/interpret.sh) ;;
			lines) files=$(printf "%s\n%s" "$files" rattle/lines/make.py) ;;
			esac
			files=$(printf "%s\n%s" "$files" rattle/steps.py)
			hash=$(printf "%s\n" "$files" | sort | xargs sha256sum | sha256sum)
			hash=${hash%% *}
			cd /bundle
			printf "%s %s\n" "$hash" "$helper" >>stdlib/helpers.sha256
		fi
	done
	tar --create --sort=name --format=gnu --owner=0 --group=0 --numeric-owner --mode=u=rwX,go=rX --mtime=@0 stdlib' |
	zstd -3 -T0 -q -f -o "$output"
sha256sum "$output"
