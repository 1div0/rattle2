# [S] Complete the remaining mir2llvm ThinLTO and hosted-allocator measurements

## Goal

Record the remaining pinned cross-host measurements for the ThinLTO and
standalone hosted-allocator work delivered by PR [#631](https://github.com/kixel-ai/snek/pull/631).
The available wasm-size lane is recorded in the current follow-up. The x86-64,
Rattle's `library/heap`, and hosted Rattle self-compilation lanes remain open
until their outside prerequisites are available.

Keep the proof boundary explicit. Rattle proves the pinned MIR,
`mir2llvm-tv` validates the covered pre-optimization translation, and linking,
allocator behavior, ThinLTO behavior, and measurements remain tested only.

## Plan

- Run the pinned `just llvm-bench` matrix on x86-64 with 1, 4, and 64 CGUs,
  covering system, mimalloc, and `library/heap` where the object is available,
  and record instructions, cycles, wall time, peak RSS, binary size, and
  compile metrics.
- Obtain or build the proved `library/heap` object and add matched rows for
  `moq_wire`, `moq_track`, and hosted Rattle self-compilation.
- Run the hosted Rattle self-compilation benchmark when its compiler package
  is available.

## Waiting

- Maintainer (action): provide a PMU-capable x86-64 host where the benchmark
  counters are available and the `perf` workload is visible inside the sandbox.
- kixel-ai/rattle: provide a linkable proved `library/heap` allocator object.
- kixel-ai/rattle: provide the hosted compiler package needed to benchmark
  Rattle self-compilation.

## Related

- [mir2llvm: close 8%-39% runtime gap vs Rattle O3](https://github.com/kixel-ai/rattle2/issues/595) - parent tracking issue
- [Consume proved kixel-ai/rattle MIR optimization metadata in mir2llvm](/quest/m21/mir2llvm-consume-mir-opt-metadata.md) - companion MIR metadata quest closing #595

## Hosts

- x86_64 - PMU and wall-time benchmark lanes
- linux - wasm32 `just llvm-web` and binary-size comparison
