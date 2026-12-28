# mir2llvm LLVM-first backend convergence

## Goal

Converge [`mir2llvm`](/mir2llvm) as the LLVM-first backend tracking [`kixel-ai/rattle#27`](https://github.com/kixel-ai/rattle/pull/27): close measured runtime performance gaps against Rattle `-O3` ([#595](https://github.com/kixel-ai/rattle2/issues/595)), lower new MIR ops added in `kixel-ai/rattle`, and reach hosted Linux syscall parity while keeping `x86-model` intact for self-hosting and long-term convergence.

Non-goals: investing in unproved x86-64 O3 passes inside Rattle's native backend, adding LLVM `allockind`/`alloc-family` to allocator declarations (which breaks `fallible_allocations`), replacing host `malloc` inside shared FFI libraries (`lib*.so`/`*.dylib`/`*.dll`), or exposing PGO knobs before a shipping consumer pulls them.

## Plan

- **Runtime performance track ([#595](https://github.com/kixel-ai/rattle2/issues/595)), split into three independently landable quests:**
  1. [`mir2llvm-bench-lto-pic-avx2`](/quest/m21/mir2llvm-bench-lto-pic-avx2.md) (`[S]`, ready now): add pinned whole-program hosted attribution to [`mir2llvm/bench/bench.py`](/mir2llvm/bench/bench.py) so C-ABI crossing overhead is separated from codegen and allocation, run post-link optimization over bitcode-linked `runtime.c` (keeping `allockind`/`alloc-family` omitted), drop unconditional `-relocation-model=pic` on standalone hosted executables, and disassemble/profile the `h264_transform` `x86-64-v3` slowdown.
  2. [`mir2llvm-thinlto-and-hosted-allocator`](/quest/m21/mir2llvm-thinlto-and-hosted-allocator.md) (`[M]`, after Quest 1): eliminate the 6%–20% multi-unit slowdown via ThinLTO across CGUs and expose an opt-in fast allocator (`mimalloc` or `library/heap`) strictly for standalone hosted executables.
  3. [`mir2llvm-consume-mir-opt-metadata`](/quest/m21/mir2llvm-consume-mir-opt-metadata.md) (`[M]`, waiting on `kixel-ai/rattle`'s `quest/m2/mir-export-opt-metadata.md` + `snek.toml` pin bump): consume additive proved `noalias`/`inbounds` metadata and optional pre-scalarized MIR through `mirtext`, `rattle-ir`, `mir2llvm`, and `mir2llvm-tv`, enabling by default only levers with verified translation validation and measured cross-target wins.
- **Companion convergence tracks in `m21`:** lowering new MIR ops exported by `kixel-ai/rattle` and hosted Linux syscall parity tracking [`kixel-ai/rattle#27`](https://github.com/kixel-ai/rattle/pull/27).
- **What is proven vs validated vs tested:**
  - **Proven** by Rattle (AnTT): 64-bit MIR of each Rattle crate (and any future MIR-level `noalias`/`inbounds`/scalarization facts proven by `kixel-ai/rattle`).
  - **Validated** by [`mir2llvm-tv`](/mir2llvm-tv) (Z3/Bitwuzla SMT): `-O0` LLVM IR against MIR on x86-64 Linux and `wasm32` (not a Rattle proof; trusts `mirtext`, `rattle-ir`, `rattle-lower`, the solvers, and the checker).
  - **Tested only:** LLVM `opt`/`llc`/ThinLTO passes, C runtime (`runtime.c` / `hosted.c`), allocator integration, PIC/PIE linking, and `just llvm-bench` runtime measurements across `x86-64`, `aarch64`, and `wasm32`.

**Decisions (2026-12-28, maintainer):**

- ✅ Create new milestone `quest/m21/` for `mir2llvm` LLVM-first backend convergence instead of overloading `quest/m19/` (rejected: adding long-tail `kixel-ai/rattle` m1/m2/m4 companion quests to `m19`).
- ✅ Split [#595](https://github.com/kixel-ai/rattle2/issues/595) into three independently landable quests: measurement/LTO/PIC/AVX2 diagnosis first (`[S]`), then ThinLTO + opt-in hosted-only allocator (`[M]`), then `Waiting` MIR-metadata consumption (`[M]`) (rejected: bundling all 5 interventions into one `[XL]` quest; planning only Quest 1 and leaving #595 without follow-up quests).
- ✅ Drop `allockind`/`alloc-family` for soundness: [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs#L154-L166) already emits `noalias`, `allocalign`, and `allocsize(0)` and intentionally omits `allockind`/`alloc-family` because LLVM uses `allockind` to optimize away unused allocations as succeeding, breaking `fallible_allocations` (rejected: adding `allockind`/`alloc-family`).
- ✅ Defer PGO knobs until a shipping consumer (`moq-relay`/`kodecs`/`klaw`) pulls them, and keep shared FFI libraries (`lib*.so`/`*.dylib`/`*.dll`) on host `malloc` — scoping opt-in fast allocators (`mimalloc` or `library/heap`) to standalone hosted executables only (rejected: exposing PGO knobs now; replacing host `malloc` inside shared FFI libs).
- ✅ Keep proven MIR claims strictly distinct from translation-validated (`mir2llvm-tv`) and tested LLVM performance/codegen claims; land each intervention individually with pinned measurement and cross-target regression checks (`x86-64`, `aarch64`, `wasm32`).
