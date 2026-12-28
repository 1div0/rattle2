# [M] Add ThinLTO across mir2llvm CGUs and opt-in allocator for standalone hosted binaries

## Goal

Eliminate the 6%–20% multi-unit runtime penalty on large [`mir2llvm`](/mir2llvm) hosted builds by adding ThinLTO across codegen units (CGUs), and expose an opt-in fast allocator (`mimalloc` or Rattle's `library/heap`) strictly for standalone hosted executables without changing shared-library FFI allocator ABI — gating each intervention individually with pinned runtime, compile-time, peak-RSS, and cross-target regression checks.

Non-goals: replacing host `malloc` inside shared FFI libraries (`lib*.so`, `*.dylib`, `*.dll`), exposing PGO knobs before a shipping consumer (`moq-relay`, `kodecs`, `klaw`) pulls them, adding `allockind`/`alloc-family` to allocator declarations, or changing MIR proof semantics.

## Plan

Decided 2026-12-28 (maintainer):
- ✅ Keep shared FFI libraries (`lib*.so`/`*.dylib`/`*.dll`) on host `malloc` and scope opt-in fast allocators (`mimalloc` or `library/heap`) strictly to standalone hosted executables (rejected: replacing host `malloc` inside shared FFI libs).
- ✅ Defer PGO knobs until a shipping consumer (`moq-relay`/`kodecs`/`klaw`) pulls them (rejected: exposing PGO flags speculatively now).
- ✅ Keep `allockind`/`alloc-family` omitted from [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs#L154-L183) and keep `runtime.c`'s underlying allocator calls opaque to LLVM to preserve `fallible_allocations` soundness under ThinLTO (rejected: adding `allockind`).
- ✅ Keep proven MIR claims strictly distinct from translation-validated (`mir2llvm-tv`) and tested LLVM codegen/performance claims, gating each intervention individually with pinned measurement (`just llvm-bench` on `x86-64`/`aarch64`, plus `just llvm-web` and `.wasm` code size on `wasm32`).

Steps (land and measure ThinLTO and the hosted allocator independently):

1. **ThinLTO across multi-CGU `mir2llvm` builds:**
   - Today [`mir2llvm/src/units.rs`](/mir2llvm/src/units.rs#L27) copies cross-unit functions up to `SMALL = 64` statements as `available_externally`, and [`mir2llvm/src/units.rs`](/mir2llvm/src/units.rs#L274-L316) compiles each CGU independently with `opt` + `llc`. Per [`docs/mir2llvm.md`](/docs/mir2llvm.md#a-program-that-calls-rust) (lines 50–62), 4–64 CGUs incur a 6%–19% slowdown on `moq_wire`, `moq_track`, and `varint` while expanding `moq_wire`'s LLVM IR text from 10 MB to 40 MB at 64 CGUs.
   - Add a ThinLTO pipeline for multi-unit optimized builds (`level >= 2`): emit ThinLTO summary bitcode per CGU (plus bitcode `runtime.bc` compiled with opaque libc allocator calls as established in Quest 1 so `fallible_allocations` cannot be folded away during ThinLTO inlining) and run parallel ThinLTO codegen via `ld.lld`/`ld64.lld` (`--thinlto-jobs=<jobs>`, already linked in [`nix/shells/llvm.nix`](/nix/shells/llvm.nix#L10-L12); if `llvm-lto2` is chosen instead, add it to [`nix/shells/llvm.nix`](/nix/shells/llvm.nix#L10)), leaving fast `-O0` builds non-LTO.
   - Measure whether `available_externally` cross-unit copies (`SMALL = 64`) can be dropped or reduced when ThinLTO is enabled to recover compile-time IR/RAM overhead without hurting runtime.
   - Wire multi-CGU + ThinLTO into [`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L350-L398) (which currently runs single-unit `NonZeroUsize::MIN` at lines 354 and 361 on `LinuxArm64 | MacArm64` per `host_target()` at lines 166–173, keeping Rattle's verified native x86-64 backend default on `x86_64-linux`) and [`mir2llvm/examples/hosted.rs`](/mir2llvm/examples/hosted.rs#L59-L87) (which supports all native hosts including `x86-64` benchmarks/opt-in executables), incorporating the LTO mode into `Builder::build`'s cache key ([`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L283-L295)). Update `check_tools_with_path` ([`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L186-L215)) and [`docs/proving.md`](/docs/proving.md#in-another-repository) for every linker/LTO tool required on `PATH`.

2. **Opt-in fast allocator for standalone hosted executables only:**
   - [`mir2llvm/src/runtime.c`](/mir2llvm/src/runtime.c#L1-L85) forwards `mir2llvm_allocate*`, `mir2llvm_deallocate`, and `mir2llvm_reallocate` to libc `malloc`/`calloc`/`realloc`/`free`/`posix_memalign`. [`mir2llvm/examples/hosted.rs`](/mir2llvm/examples/hosted.rs#L4-L5) and [`mir2llvm/examples/hosted.rs`](/mir2llvm/examples/hosted.rs#L62-L76) already link a custom `lib/malloc.o` under `--musl ROOT`, while [`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L364-L396) always links host `libc` `malloc`. Per [`docs/mir2llvm.md`](/docs/mir2llvm.md#what-it-builds) (line 193), `mimalloc` cut 7% of instructions on `moq_wire` when measured on **`mir2rs`** (unmeasured so far on `mir2llvm` hosted builds).
   - Using the whole-program attribution harness from [`/quest/m21/mir2llvm-bench-lto-pic-avx2.md`](/quest/m21/mir2llvm-bench-lto-pic-avx2.md), benchmark `mimalloc` vs Rattle's `library/heap` vs system `malloc` on `moq_wire`, `moq_track`, and hosted `rattle` self-compilation (measuring instructions, cycles, wall time, RSS, and binary size).
   - Expose an explicit opt-in allocator option for standalone hosted executables (`snek` hosted builds and `mir2llvm/examples/hosted.rs`), keyed in `Builder::build`'s cache key ([`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L283-L295)). Keep shared FFI libraries built by [`mir2llvm/src/library.rs`](/mir2llvm/src/library.rs) strictly on host `malloc`, and fail loudly if an incompatible flag combination is requested (such as custom allocator + `--asan`).
   - Test `fallible_allocations` (including the unused-huge-allocation elision test under ThinLTO + opt-in allocator), over-aligned allocations (`align > 16`), zeroed allocations, and `realloc` growth/shrink paths under the opt-in allocator.

3. **Verification (proven vs validated vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged (if `library/heap` is compiled for standalone executables, its MIR is proven by Rattle while its LLVM lowering and linking remain tested).
   - **Validated:** `just tv` (`mir2llvm-tv`) stays green on all validated functions (pre-`opt` IR semantics unchanged).
   - **Tested only:** Record pinned before/after numbers for 1, 4, and 64 CGUs (with and without ThinLTO) and for each hosted allocator option across `x86-64` and `aarch64` Linux (runtime, compile wall time, peak RSS, and binary size), confirm zero regressions on `wasm32` (`just llvm-web` + `.wasm` size) and shared-library FFI builds, run hosted fixture tests, the ThinLTO `fallible_allocations` test, and `just ci`, and update [`docs/mir2llvm.md`](/docs/mir2llvm.md).

## Required

- [Attribute mir2llvm runtime gaps, optimize linked runtime.c, drop standalone PIC, and diagnose h264_transform AVX2](/quest/m21/mir2llvm-bench-lto-pic-avx2.md) - establishes pinned whole-program benchmark attribution and baseline post-link `runtime.c` optimization

## Related

- [mir2llvm: close 8%-39% runtime gap vs Rattle O3](https://github.com/kixel-ai/rattle2/issues/595) - parent tracking issue
- [Consume proved kixel-ai/rattle MIR optimization metadata in mir2llvm](/quest/m21/mir2llvm-consume-mir-opt-metadata.md) - companion MIR metadata quest closing #595

## Hosts

- linux - benchmarks multi-CGU ThinLTO and standalone hosted allocators on x86-64 and ARM64
- x86_64
- aarch64
