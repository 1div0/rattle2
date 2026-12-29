# [S] Complete the remaining mir2llvm ThinLTO and hosted-allocator measurements

## Goal

Record the remaining pinned cross-host measurements for the ThinLTO and
standalone hosted-allocator work delivered by PR [#631](https://github.com/kixel-ai/snek/pull/631).
The implementation, ARM64 benchmark rows, allocator fixtures, translation
validation, and CI gates are complete in that PR. This follow-up records only
the lanes that were unavailable in that checkout: x86-64, Rattle's
`library/heap`, hosted Rattle self-compilation, and wasm32 binary size.

No implementation changes are planned unless one of these measurements exposes
a regression. Keep the proof boundary explicit. Rattle proves the pinned MIR,
`mir2llvm-tv` validates the covered pre-optimization translation, and the
linking, allocator behavior, ThinLTO behavior, and measurements remain tested.

## Plan

- Run the pinned `just llvm-bench` matrix on x86-64 with 1, 4, and 64 CGUs,
  covering system, mimalloc, and `library/heap` where the object is available,
  and record instructions, cycles, wall time, peak RSS, binary size, and compile
  metrics.
- Obtain or build the proved `library/heap` object and add matched rows for
  `moq_wire`, `moq_track`, and hosted Rattle self-compilation.
- Run the hosted Rattle self-compilation benchmark and `just llvm-web`, then
  record wasm32 binary sizes for the same relevant configurations.
- Update [`docs/mir2llvm.md`](/docs/mir2llvm.md) with the pinned rows and keep
  the unavailable-lane notes until each measurement is present.

Decided 2026-12-29 (maintainer): keep ThinLTO and record the measured ARM64
results in PR #631. Leave x86-64, `library/heap`, hosted self-compilation, and
wasm binary-size lanes explicitly unclaimed until the required hosts and
artifacts are available.

Parked: parked/m21/mir2llvm-thinlto-and-hosted-allocator @ e0700ad50aab5221273464c8a0f6fc0520406422 (https://github.com/kixel-ai/snek/pull/631)

## Related

- [mir2llvm: close 8%-39% runtime gap vs Rattle O3](https://github.com/kixel-ai/rattle2/issues/595) - parent tracking issue
- [Consume proved kixel-ai/rattle MIR optimization metadata in mir2llvm](/quest/m21/mir2llvm-consume-mir-opt-metadata.md) - companion MIR metadata quest closing #595

## Hosts

- x86_64 Linux - PMU and wall-time benchmark lanes
- wasm32 - `just llvm-web` and binary-size comparison
