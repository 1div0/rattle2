# snek ffi v2: async bindings and foreign Rust drivers for moq-ffi

## Goal

Extend `snek ffi` beyond sync pure-Rattle libraries so `moq-dev/moq`'s `rs/moq-ffi` can cut directly from UniFFI to `snek ffi` without ever adopting `rust2-ffi`: supporting Rattle FFI facade crates linked with foreign `extern "C"` Rust `staticlib` drivers (`moq-tokio`, `moq-video`, `moq-audio`) plus async task handles, cancellation dispatch, runtime shutdown, and Python post-`fork` safety across all eight native languages.

## Plan

- **Skip `rust2-ffi` completely:** `moq` drops its `0.23/ffi-exporter.md` migration to `rust2-ffi` ([moq-dev/moq#13782](https://github.com/moq-dev/moq/issues/13782)) and keeps working UniFFI on `rs/moq-ffi` until these two `snek ffi` v2 capabilities land.
- **Explicit trust base:** Rattle proves the MIR of the facade and every pure core; foreign `extern "C"` Rust `staticlib` drivers (`moq-tokio`, `moq-video`, `moq-audio`) rest on audited `imports.axioms` and tests, never claiming proofs over OS/GPU/Tokio internals.
- **No `rustc_private`:** every FFI shape continues to come from Rattle's interface (in the `.rpkg.zst` bundle) and `mir2llvm`, with zero nightly Rust extractor.
- **Decided 2026-12-27 (maintainer, `/quest-plan`):** ✅ keep `m18` in scope (hard product goal: stop using UniFFI), gated behind `snek-v0.2.0` + Vertical Slice #1/#2 graduations (`retire-kodecs-h265` + `retire-moq-auth`) so ARM64 proving and first graduations land first (rejected: dropping `m18` to keep UniFFI; unblocking `m18` ahead of Slice #1/#2).

## Required

- [Retire kodecs_h265 and rbsp shadow ports after kodecs graduation](/quest/m9/graduate/retire-kodecs-h265.md) - graduate Slice #1 first
- [Retire moq_auth shadow port after moq graduation](/quest/m14/retire-moq-auth.md) - graduate Slice #2 first

## Related

- [Release `snek-v0.2.0` with bwrap-free ARM64 Linux proving](/quest/m19/release-snek-v0-2-0.md) - ships multi-arch `snek` before `m18` expansion
