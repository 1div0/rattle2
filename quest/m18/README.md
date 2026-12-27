# snek ffi v2: async bindings and foreign Rust drivers for moq-ffi

## Goal

Extend `snek ffi` beyond sync pure-Rattle libraries so `moq-dev/moq`'s `rs/moq-ffi` can cut directly from UniFFI to `snek ffi` without ever adopting `rust2-ffi`: supporting Rattle FFI facade crates linked with foreign `extern "C"` Rust `staticlib` drivers (`moq-tokio`, `moq-video`, `moq-audio`) plus async task handles, cancellation dispatch, runtime shutdown, and Python post-`fork` safety across all eight native languages.

## Plan

- **Skip `rust2-ffi` completely:** `moq` drops its `0.23/ffi-exporter.md` migration to `rust2-ffi` ([moq-dev/moq#13782](https://github.com/moq-dev/moq/issues/13782)) and keeps working UniFFI on `rs/moq-ffi` until these two `snek ffi` v2 capabilities land.
- **Explicit trust base:** Rattle proves the MIR of the facade and every pure core; foreign `extern "C"` Rust `staticlib` drivers (`moq-tokio`, `moq-video`, `moq-audio`) rest on audited `imports.axioms` and tests, never claiming proofs over OS/GPU/Tokio internals.
- **No `rustc_private`:** every FFI shape continues to come from Rattle's interface (in the `.rpkg.zst` bundle) and `mir2llvm`, with zero nightly Rust extractor.

## Required

- [Retire `kodecs_h265` and `rbsp` shadow ports after `kodecs` graduation](/quest/m9/graduate/retire-kodecs-h265.md) - new `m18` feature expansion is paused until the first two graduations retire (Decided 2026-12-27)
- [Retire `moq_auth` shadow port after `moq` graduation](/quest/m14/retire-moq-auth.md) - new `m18` feature expansion is paused until the first two graduations retire (Decided 2026-12-27)
