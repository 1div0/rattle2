# Retire Wave 1 moq shadow ports after graduation

## Goal

Retire the four remaining Wave 1 `moq` shadow ports (`moq_msf`, `moq_json`, `moq_mux_core`/`moq_jitter`, and `qmux`) from `rattle2` once each graduates canonically into `moq-dev/moq` for Rust (with JS cutover decoupled behind [`mir2llvm-wasm32-spike.md`](/quest/m14/mir2llvm-wasm32-spike.md)), repointing remaining ungraduated `rattle2` crates onto `moq-dev/moq` via pinned `[external.*]` Git dependencies. (`kongest`'s non-graduating shadow facade/parity harness is deleted separately by [`delete-kongest-shadow-harness.md`](/quest/m9/graduate/delete-kongest-shadow-harness.md); `moq_mux_fmp4`, `mux_*`, and `av1_sequence` stay in `rattle2` until `kodecs_h264` graduates to `moq-dev/kodecs` in Wave 2.)

## Plan

- **Decided 2026-12-27 (maintainer, `/quest-plan`):** ✅ Decouple Rust graduation from JS cutover across Slice #2 and Wave 1 while [`mir2llvm-wasm32-spike.md`](/quest/m14/mir2llvm-wasm32-spike.md) settles the web backend, replace `retire-kongest.md` with direct non-graduating harness deletion ([`delete-kongest-shadow-harness.md`](/quest/m9/graduate/delete-kongest-shadow-harness.md)), and fix stale waits on `moq-dev/moq#14291`–`#14295` (which were closed `NOT_PLANNED` in `moq-dev/moq` pending `#13783` and the web backend settling). The replacement Rust-only Wave 1 graduation issues are **not filed yet** and will be filed in `moq-dev/moq` as part of completing `retire-moq-auth` once `moq-dev/moq#13783` (`rs/moq-auth`) lands and proves the Rust graduation template (rejected: leaving waits pointed at `NOT_PLANNED` closed issues; keeping `kongest` in Wave 1).
- **Single shared `moq-dev/moq` commit rule:** Because `snek` pulls transitive dependencies beside each `[external.*]` pin and refuses two crates of the same name from different commits ([README](/docs/proving.md#a-crates-snektoml)), every retirement quest that adds or updates a `moq-dev/moq` `[external.*]` pin must advance **all** `moq-dev/moq` `[external.*]` entries in root [`snek.toml`](/snek.toml) (`kio`, `paths`, `kixel_net` from `retire-moq-auth`, plus any earlier Wave 1 pins) together to one shared landed `moq-dev/moq` commit SHA (and match `moq-dev/kodecs` commit SHAs wherever both repos pin `rbsp`).
- **Ordering:** `retire-moq-msf`, `retire-moq-json`, and `retire-moq-mux` unblock independently once `retire-moq-auth` lands and each crate's re-filed Rust graduation lands on `moq-dev/moq` `main` (`retire-moq-mux` also requires `retire-kodecs-h265` for `rbsp`). `retire-qmux` requires `retire-moq-mux` first so `rangemap` moves into `moq-dev/moq` once under a single owner.

## Required

- [Retire moq_auth shadow port after moq graduation](/quest/m14/retire-moq-auth.md) - establishes `moq-dev/moq` as the canonical `[external.*]` source for `kio`, `paths`, and `kixel_net`
