#!/usr/bin/env bash
# third_party.sh prove PROGRAM... | tests [NAME...] | bench SNEK PARITY_CRYPTO
#
# Works on the programs that fetch.sh got, in the sandbox and with no network. `prove` proves these and all below them, as
# prove.py says. `tests` runs their own tests on what it made, as theirs.py says. `bench` times it as bench.py says, with
# these two programs of ours. Their proofs have a folder of their own, since a BUILD.bazel runs as a program there.
set -euo pipefail

cd "$(dirname "$0")/../.."
work=$PWD/.tmp/third-party
sandbox=(rattle/sandbox.sh --offline --empty-home --proofs-in "$work/proofs" --ro-bind "$work/src" /third_party)
step=$1
shift
case $step in
prove) exec "${sandbox[@]}" python3 -I /ours/corpus/prove.py "$@" ;;
tests)
	rm -rf "$work/part"
	mkdir "$work/part"
	path=$(dirname "$(realpath "$(command -v openssl)")"):$(dirname "$(command -v python3)")
	"${sandbox[@]}" --bind "$work/part" /recorded /usr/bin/env PATH="$path:/usr/bin" OPENSSL_LIB="$OPENSSL_LIB" \
		python3 -I /ours/corpus/theirs.py $(($(nproc) / 2)) "$@"
	# requests.py takes only what all of the tests sent, or it would leave out what the others test.
	if [ $# = 0 ]; then rm -rf "$work/recorded" && mv -T "$work/part" "$work/recorded"; fi
	;;
bench)
	[ "$(uname -m)" = x86_64 ] || {
		echo "error: bench requires Rattle's x86-64-only /verdicts/bench.run" >&2; exit 1
	}
	# What reads the MIR for mir2rs.
	rattle/corpus/stage.sh corpus
	# The sandbox has the Nix store, and so the dev shell's compiler.
	path=$(dirname "$(realpath "$(command -v rustc)")"):$(dirname "$(realpath "$(command -v cc)")")
	exec rattle/sandbox.sh --offline --read-proofs --ro-bind "$work/src" /third_party --ro-bind "$work/proofs/verdicts" /verdicts \
		--ro-bind "$(realpath "$1")" /mir2rs/snek --ro-bind "$PWD/mir2rs-rt/src" /mir2rs-rt/src --ro-bind "$(realpath "$2")" /parity-crypto \
		/usr/bin/env PATH="$path:/usr/bin" python3 -I /ours/corpus/bench.py
	;;
esac
