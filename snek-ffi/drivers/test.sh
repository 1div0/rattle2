#!/usr/bin/env bash
# Use a private snapshot both for packing (which requires a commit) and for the two broken builds.
set -euo pipefail
cd "$(dirname "$0")/../.."
[ "$(uname -sm)" = "Linux x86_64" ] || exit 0
mkdir -p .tmp
work=$(mktemp -d "$PWD/.tmp/drivers.XXXXXX")
trap 'rm -rf "$work"' EXIT
cp "$(git rev-parse --git-path index)" "$work/index"
tree=$(export GIT_INDEX_FILE=$work/index && git add -A && git write-tree)
commit=$(git -c user.name=test -c user.email=test@example.com commit-tree "$tree" -p HEAD -m "courier test")
git clone -q --shared --no-checkout . "$work/repo"
(
	cd "$work/repo"
	git checkout -q --detach "$commit"
	rattle/snek.sh fetch courier courier_c courier_py
	rattle/snek.sh ffi pack courier --lang c,go,python --target linux-x64 --out "$work/pack" >/dev/null

	# Simulate a platform linker which exposed a driver symbol despite our allowlist.
	cat >"$work/leak" <<-'LINKER'
		#!/usr/bin/env bash
		set -eu
		sed -i 's/global:/global: courier_driver_open;/' work/exports.map
		exec clang "$@"
	LINKER
	chmod +x "$work/leak"
	if CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=$work/leak rattle/snek.sh c courier_c >"$work/link.log" 2>&1; then
		echo "accepted a driver export" >&2
		exit 1
	fi
	grep -F 'Nobody asked for: courier_driver_open' "$work/link.log" || {
		cat "$work/link.log" >&2; exit 1
	}

	snek-ffi/drivers/consume.sh "$work"
	sed -i '/^axiom courier_raw::open/,$d' rattle/courier/imports.axioms
	if rattle/snek.sh prove --check courier >"$work/prove.log" 2>&1; then
		echo "accepted a proof missing a driver axiom" >&2
		exit 1
	fi
	grep -F 'imports.axioms: the proof takes other contracts' "$work/prove.log" || {
		cat "$work/prove.log" >&2; exit 1
	}
	# Removing the mapping as well must still fail against the MIR declarations.
	sed -i '/^"courier_raw::open"/d' rattle/courier/snek.toml
	if rattle/snek.sh prove --check courier >"$work/mapping.log" 2>&1; then
		echo "accepted a proof missing both mapping and axiom" >&2
		exit 1
	fi
	grep -F 'courier_raw::open is missing from [c.imports]' "$work/mapping.log" || {
		cat "$work/mapping.log" >&2; exit 1
	}
)
