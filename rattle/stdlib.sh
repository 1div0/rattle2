#!/usr/bin/env bash
# stdlib.sh OUTPUT [COMPILER SHA256]
#
# Builds the bundle that `snek toolchain` downloads, from the pinned source: the compiler, the logic, and the standard
# library with its proofs. Two builds give the same bytes. OUTPUT is a .tar.zst file, which this replaces.
#
# On ARM64 it also has the tools that x86-64 hosts compile themselves, each as a static executable, and `helpers.sha256` with the
# hash of each one's sources. There, run it in `nix develop .#bootstrap`, inside the general shell, with what `bootstrap-arm64.sh`
# made as COMPILER, and with SNEK_BOOTSTRAP naming the folder that `packages.sh` wrote from this revision.
set -euo pipefail

[ $# = 1 ] || [ $# = 3 ] || {
	echo "usage: $0 OUTPUT [COMPILER SHA256]" >&2; exit 2
}
output=$(realpath "$1")
if [ $# = 3 ]; then
	compiler=$(realpath "$2")
	[[ $3 =~ ^[a-f0-9]{64}$ ]] || {
		echo "error: expected a SHA-256" >&2; exit 2
	}
fi
if [ "$(uname -m)" = aarch64 ]; then
	bootstrap=$(realpath "${SNEK_BOOTSTRAP:?set it to the folder that rattle/packages.sh wrote from this revision}")
fi
cd "$(dirname "$0")/.."
pins=$(rattle/snek.sh pins)
eval "$pins"

if [ $# = 1 ]; then
	compiler=$RATTLE_CACHE/src/rattle/build/rattle
else
	RATTLE_SHA256=$3
fi

work=$(mktemp -d "$RATTLE_CACHE/work.XXXXXX")
# What it copies of the cached source can't be written to.
trap 'chmod -R u+w "$work" && rm -rf "$work"' EXIT
mkdir -p "$work/bundle/stdlib"
cp "$compiler" "$work/bundle/stdlib/rattle"
sha256sum --check <<<"$RATTLE_SHA256  $work/bundle/stdlib/rattle"

# Only antt can print listings.rt. On ARM the bootstrap's x86 musl toolchain can't run,
# so build native antt inside the same isolated --build sandbox.
listings() {
	cp -r "$RATTLE_CACHE/src" "$work/build"
	# The source tree is shared read-only. The bootstrap mutates this private copy.
	chmod -R u+rwX "$work/build"
	rm -rf "$work/build/rattle/build"
	mkdir "$work/build/rattle/build"
	rattle/sandbox.sh --build "$work/build" /ours/fetch.sh
	if [ "$(uname -m)" = aarch64 ]; then
		rattle/sandbox.sh --offline --build "$work/build" bash -euo pipefail -c '
			env -C ../antt cargo build --release --offline --locked --package antt \
				--target-dir /rattle/rattle/build/cargo \
				--config profile.release.lto=false --config profile.release.codegen-units=16 >&2
			cat compiler/backend/abi/tables/listings/line.rt
			build/cargo/release/antt nf --whole --no-cache compiler/backend/abi/tables/assembly/src/Print.antt text | tr -d "\""' >"$work/listings.rt"
	else
		rattle/sandbox.sh --offline --build "$work/build" bash -euo pipefail -c '
			source bootstrap/steps.sh
			build_antt --config profile.release.lto=false --config profile.release.codegen-units=16
			generate_sources'
		rattle/sandbox.sh --offline --build "$work/build" cat build/compiler/backend/abi/tables/listings/src/lib.rt >"$work/listings.rt"
	fi
}
listings &
antt=$!
status=0
rattle/sandbox.sh --offline --empty-home --bind "$work/bundle/stdlib" /stdlib python3 -I /ours/steps.py stdlib || status=$?
wait "$antt"
[ "$status" = 0 ] || exit "$status"
mv "$work/listings.rt" "$work/bundle/stdlib/"

expected_machine=0
case "$(uname -m)" in
x86_64) expected_machine=62 ;;
aarch64) expected_machine=183 ;;
*)
	echo "error: unsupported helper host architecture $(uname -m)" >&2; exit 1
	;;
esac
compiler_magic=$(od -An -tx1 -N4 "$work/bundle/stdlib/rattle" | tr -d ' \n')
compiler_machine=$(od -An -tu2 -j18 -N2 "$work/bundle/stdlib/rattle" | tr -d ' \n')
if [ "$compiler_magic" != 7f454c46 ] || [ "$compiler_machine" != "$expected_machine" ]; then
	echo "error: the bundled compiler is not an ELF for $(uname -m)" >&2
	exit 1
fi

if [ "$(uname -m)" = aarch64 ]; then
	rattle/helpers.sh >"$work/bundle/stdlib/helpers.sha256"
	cmp "$bootstrap/helpers.sha256" "$work/bundle/stdlib/helpers.sha256" || {
		echo "error: the packages in $bootstrap are of other sources than this revision" >&2
		exit 1
	}
	rattle/bootstrap-arm64-tools.sh "$bootstrap" "$work/bundle/stdlib"
	# Of what `mir2llvm/examples/hosted.rs` and `bootstrap-arm64.sh` link into each.
	mkdir "$work/bundle/stdlib/licenses/static"
	cp "$RATTLE_CACHE"/src/rattle/bootstrap/LICENSE-{MUSL,LIBUNWIND} "$MIR2LLVM_MUSL/LICENSE-MIMALLOC" "$work/bundle/stdlib/licenses/static"
fi

# Every step starts without AnTT's cache, so nobody needs one. A file in both logics is stored once.
# shellcheck disable=SC2016 # The inner Bash expands it.
rattle/sandbox.sh --offline --empty-home --bind "$work/bundle" /bundle bash -euo pipefail -c '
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
