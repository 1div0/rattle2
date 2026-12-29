#!/usr/bin/env bash
# Run one Cargo task in an exclusive lane of the checkout's bounded target pool.
# The lock is held for the whole command, so Cargo never mixes incompatible
# flags or profiles in a target directory.
set -euo pipefail

if [ "$#" -eq 0 ]; then
	echo "usage: $0 COMMAND [ARGUMENT...]" >&2
	exit 2
fi

root=$(cd -- "$(dirname -- "$0")/.." && pwd)
pool="$root/.tmp/targets"
mkdir -p "$pool"

for lane in 0 1 2 3; do
	lock="$pool/lane-$lane.lock"
	# Keep the descriptor open while the child uses this target directory.
	fd=0
	eval "exec {fd}>\"$lock\""
	if flock -n "$fd"; then
		export CARGO_TARGET_DIR="$pool/lane-$lane"
		exec "$@"
	fi
	eval "exec {fd}>&-"
done

# All lanes are busy. Waiting on the first one keeps the pool bounded while
# avoiding a polling loop.
lock="$pool/lane-0.lock"
fd=0
eval "exec {fd}>\"$lock\""
flock "$fd"
export CARGO_TARGET_DIR="$pool/lane-0"
exec "$@"
