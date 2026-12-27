#!/bin/sh
# Cargo and the linker see a private copy of the declared workspace and proof inputs.
set -eu
# Cargo changes directory for build scripts, so its private directories
# must still resolve from there.
export HOME="$PWD/home" TMPDIR="$PWD/tmp"
cargo vendor --offline --locked --quiet --manifest-path tests/image/native/image/Cargo.toml tmp/vendor >/dev/null
printf '[source.crates-io]\nreplace-with = "copies"\n[source.copies]\ndirectory = "%s"\n' \
	"$PWD/tmp/vendor" >home/config.toml
export CARGO_HOME="$PWD/home" CARGO_TARGET_DIR="$PWD/tmp/target"
export RUSTFLAGS="--remap-path-prefix=$PWD=."
cargo build --release --locked --offline --manifest-path tests/image/native/image/Cargo.toml
cp tmp/target/release/native-image "$1"
