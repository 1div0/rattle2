#!/bin/sh
# Vendor from the local cache, then build using only the vendored copies.
set -eu
cargo vendor --offline --locked --quiet --manifest-path tests/image/native/image/Cargo.toml tmp/vendor >home/config.toml
export CARGO_HOME="$PWD/home" CARGO_TARGET_DIR="$PWD/tmp/target"
cargo build --release --locked --offline --manifest-path tests/image/native/image/Cargo.toml
cp tmp/target/release/native-image "$1"
