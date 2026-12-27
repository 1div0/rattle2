#!/usr/bin/env bash
# Proves rattle/native_ffi, whose image serves MoQ over QUIC by this crate, and has moq's own client talk to it over loopback, in a
# sandbox with a network of its own.
set -euo pipefail

cd "$(dirname "$0")/../.."
rattle/snek.sh prove native_ffi
# The same commit of moq as `parity/wire`.
rattle/snek.sh upstream parity/wire
client=$(cd parity/native_moq && cargo build --release --locked --message-format=json-render-diagnostics |
	python3 -c 'import json, sys; print([it["executable"] for it in map(json.loads, sys.stdin) if it.get("executable")][-1])')
timeout 300 rattle/sandbox.sh --offline --read-proofs --ro-bind "$client" /client /client /proofs/native_ffi
