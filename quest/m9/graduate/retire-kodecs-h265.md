# [S] Retire kodecs_h265 and rbsp shadow ports after kodecs graduation

## Goal

Once `moq-dev/kodecs` owns `rbsp` and `kodecs_h265` as native Rattle ([moq-dev/kodecs#539](https://github.com/moq-dev/kodecs/issues/539)), delete `rattle/kodecs_h265`, `generated/kodecs_h265`, `rattle/rbsp`, `generated/rbsp`, the H.265 half of `parity/kodecs`, and `kodecs_h265`'s drift pin from `rattle2`, repointing remaining `rbsp`/`kodecs_h265` dependents here (`kodecs_h264`, `av1_sequence`, `moq_mux_core`, `mux_size`, `mux_sets`) to `moq-dev/kodecs` via pinned external Git dependencies.

## Plan

Decided 2026-12-25:
- ✅ Graduate `kodecs_h265` + `rbsp` first as Vertical Slice #1, exposing the generated Rattle API directly in `kodecs-h265`'s next breaking minor (rejected: starting with `moq_auth`, `kongest`, `moq_mux_core`, `kuic_base`, or `moq_wire`; keeping a thin `Arc<Sps>` compatibility wrapper).
- ✅ Delete `parity/<crate>`, `[oracle.files]`, and its drift pin in the same graduation cutover after migrating unique regression vectors into permanent crate tests (rejected: keeping a frozen historical Rust oracle for one release cycle).

Steps once [moq-dev/kodecs#539](https://github.com/moq-dev/kodecs/issues/539) lands on `moq-dev/kodecs` `main`:

- Verify all unique H.265 regression vectors from [`parity/kodecs`](/parity/kodecs) are covered by `moq-dev/kodecs`'s permanent test suite.
- Add pinned `[external.rbsp]` and `[external.kodecs_h265]` entries in root [`snek.toml`](/snek.toml) pointing at the landed `moq-dev/kodecs` commit SHA, so `rattle/kodecs_h264`, `rattle/av1_sequence`, `rattle/moq_mux_core`, `rattle/mux_size`, and `rattle/mux_sets` consume `kodecs`'s canonical Rattle crates with zero duplication.
- Delete `rattle/kodecs_h265`, `generated/kodecs_h265`, `rattle/rbsp`, `generated/rbsp`, and the H.265 harness/cases in `parity/kodecs` (keeping `kodecs_rtmp_wire`'s parity harness until RTMP graduates).
- Order-aware handoffs with [Retire kodecs_rtmp_wire](/quest/m9/graduate/retire-kodecs-rtmp-wire.md):
  - If `rattle/kodecs_rtmp_wire` is still in tree when H.265 retires, move the `<!-- proven: kodecs_rtmp_wire -->` `**Proven**` row from [`rattle/kodecs_h265/README.md`](/rattle/kodecs_h265/README.md) to `rattle/kodecs_rtmp_wire/README.md` (with `<!-- proven -->`) so `docs/catalog.py` still finds `kodecs_rtmp_wire` documented.
  - If `retire-kodecs-rtmp-wire` already landed, move [`parity/kodecs/src/run.rs`](/parity/kodecs/src/run.rs) to `parity/run.rs` (beside [`parity/words.rs`](/parity/words.rs)) and repoint both [`parity/kodecs_syntax/src/lib.rs`](/parity/kodecs_syntax/src/lib.rs) and [`parity/h264_decoder/src/lib.rs`](/parity/h264_decoder/src/lib.rs) to `#[path = "../../run.rs"]` before deleting `parity/kodecs/` and `[upstream.kodecs.pins].parsers`.
- Preserve AVX2 translator coverage before removing `rbsp` and `kodecs_h265`: move the `("rbsp", "%ymm")` assembly check in [`mir2rs/tests/sets.rs`](/mir2rs/tests/sets.rs) and the `rattle/rbsp` entries in [`snek/src/testing/workspace.rs`](/snek/src/testing/workspace.rs) onto staying `avx2 = true` crates (`moq_mux_core`, `wire_simd`, or `loudness`).
- Remove deleted workspace members and paths from [`Cargo.toml`](/Cargo.toml), [`quest.toml`](/quest.toml), and [`README.md`](/README.md) (updating the README to link `moq-dev/kodecs` as the source of truth for `kodecs_h265` and `rbsp`).
- Re-prove affected crates (`kodecs_h264`, `av1_sequence`, `moq_mux_core`, `moq_mux_fmp4`), upload updated MIR to `mir.moq.dev`, and verify `just ci` and `just drift` pass with `kodecs-h265` gone from drift tracking.

## Waiting

- moq-dev/kodecs: [Graduate kodecs-h265 and rbsp from rattle2 as native Rattle](https://github.com/moq-dev/kodecs/issues/539) lands on `moq-dev/kodecs` `main` (with `rbsp` + `kodecs_h265` proven via `snek`, `.crate` verified without `snek`, and unique `parity/kodecs` H.265 vectors migrated). Check that issue `#539` is closed and `kodecs-h265` builds from Rattle on `moq-dev/kodecs` `main`.

## Hosts

- linux - re-proving remaining `rbsp` dependents requires x86-64 Linux
- x86_64

## Related

- [Retire kodecs_rtmp_wire shadow port after kodecs graduation](/quest/m9/graduate/retire-kodecs-rtmp-wire.md) - shares `parity/kodecs/`, `[upstream.kodecs.pins].parsers`, and `rattle/kodecs_h265/README.md`
