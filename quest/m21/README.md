# mir2llvm LLVM-first backend convergence

## Goal

Converge [`mir2llvm`](/mir2llvm) as the LLVM-first optimizing backend for FFI libraries (`snek ffi`), web (`snek js`/`wasm32`), non-x86-64 hosted executables (`aarch64-linux` and `aarch64-darwin` via `snek`), and opt-in standalone hosted binaries (`mir2llvm/examples/hosted.rs` and benchmarks) — keeping Rattle's verified native x86-64 backend as the default on `x86_64-linux` per [`m19`](/quest/m19/README.md) and keeping `x86-model` intact for self-hosting and long-term convergence — tracking [`kixel-ai/rattle#27`](https://github.com/kixel-ai/rattle/pull/27): close measured runtime performance gaps against Rattle `-O3` ([#595](https://github.com/kixel-ai/rattle2/issues/595)), lower new MIR ops added in `kixel-ai/rattle` ([#596](https://github.com/kixel-ai/rattle2/issues/596)), and reach hosted Linux syscall parity ([#597](https://github.com/kixel-ai/rattle2/issues/597)).

Non-goals: investing in unproved x86-64 O3 passes inside Rattle's native backend, adding LLVM `allockind`/`alloc-family` to allocator declarations (which breaks `fallible_allocations`), replacing host `malloc` inside shared FFI libraries (`lib*.so`/`*.dylib`/`*.dll`), or exposing PGO knobs before a shipping consumer pulls them.

## Plan

- **Runtime performance track ([#595](https://github.com/kixel-ai/rattle2/issues/595)), split into independently landable quests, after the whole-program benchmark and the runtime optimized with the module ([#626](https://github.com/kixel-ai/rattle2/pull/626)):**
  1. [`mir2llvm-thinlto-and-hosted-allocator`](/quest/m21/mir2llvm-thinlto-and-hosted-allocator.md) (`[S]`): PR [#631](https://github.com/kixel-ai/snek/pull/631) landed the ThinLTO and standalone hosted allocator implementation plus ARM64 measurements. The quest now tracks only the unavailable x86-64, `library/heap`, hosted self-compilation, and wasm-size measurements.
  2. [`mir2llvm-consume-mir-opt-metadata`](/quest/m21/mir2llvm-consume-mir-opt-metadata.md) (`[M]`, builds on PR [#631](https://github.com/kixel-ai/snek/pull/631) and waits on `kixel-ai/rattle`'s `quest/m2/mir-export-opt-metadata.md` + `snek.toml` pin bump): consume additive proved `noalias`/`inbounds` metadata and optional pre-scalarized MIR through `mirtext`, `rattle-ir`, `mir2llvm`, and `mir2llvm-tv` (on 64-bit targets only; never on `wasm32`), enabling by default only levers with verified translation validation and measured cross-target wins.
- **Companion convergence tracks in `m21` (planned in separate PRs):**
  - Lowering new MIR ops exported by `kixel-ai/rattle` (codec SIMD, AES/SHA-512, `zeroize_bytes`, Relaxed/RMW atomics): tracked in [#596](https://github.com/kixel-ai/rattle2/issues/596).
  - Hosted Linux runtime syscall parity (`io_uring`, `SCM_RIGHTS`, `std::process::Command`): tracked in [#597](https://github.com/kixel-ai/rattle2/issues/597).
- **What is proven vs validated vs tested:**
  - **Proven** by Rattle (AnTT): 64-bit MIR of each Rattle crate (and any future MIR-level `noalias`/`inbounds`/scalarization facts proven by `kixel-ai/rattle`).
  - **Validated** by [`mir2llvm-tv`](/mir2llvm-tv) (Z3/Bitwuzla SMT): `-O0` LLVM IR against MIR on x86-64 Linux and `wasm32` (not a Rattle proof; trusts `mirtext`, `rattle-ir`, `rattle-lower`, the solvers, and the checker).
  - **Tested only:** LLVM `opt`/`llc`/ThinLTO passes, C runtime (`runtime.c` / `hosted.c`), allocator integration, PIC/PIE linking, `just llvm-bench` measurements on `x86-64` and `aarch64`, and `just llvm-web` + `.wasm` code-size checks on `wasm32`.

**Decisions (2026-12-28, maintainer):**

- ✅ Create new milestone `quest/m21/` for `mir2llvm` LLVM-first backend convergence instead of overloading `quest/m19/` (rejected: adding long-tail `kixel-ai/rattle` m1/m2/m4 companion quests to `m19`).
- ✅ Split [#595](https://github.com/kixel-ai/rattle2/issues/595) into three independently landable quests: measurement/LTO/PIC/AVX2 diagnosis first (`[S]`), then ThinLTO + opt-in hosted-only allocator (`[M]`), then `Waiting` MIR-metadata consumption (`[M]`) (rejected: bundling all 5 interventions into one `[XL]` quest; planning only Quest 1 and leaving #595 without follow-up quests).
- ✅ Drop `allockind`/`alloc-family` for soundness: [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs#L154-L166) already emits `noalias`, `allocalign`, and `allocsize(0)` and intentionally omits `allockind`/`alloc-family` because LLVM uses `allockind` to optimize away unused allocations as succeeding, breaking `fallible_allocations` (rejected: adding `allockind`/`alloc-family`).
- ✅ Defer PGO knobs until a shipping consumer (`moq-relay`/`kodecs`/`klaw`) pulls them, and keep shared FFI libraries (`lib*.so`/`*.dylib`/`*.dll`) on host `malloc` — scoping opt-in fast allocators (`mimalloc` or `library/heap`) to standalone hosted executables only (rejected: exposing PGO knobs now; replacing host `malloc` inside shared FFI libs).
- ✅ Keep proven MIR claims strictly distinct from translation-validated (`mir2llvm-tv`) and tested LLVM performance/codegen claims; land each intervention individually with pinned measurement and cross-target regression checks (`x86-64`, `aarch64`, `wasm32`).
- ✅ Spike a pure-Rust typed `mir2llvm-ir` AST shared directly with `mir2llvm-tv` (eliminating raw-text `.replace` hacks and testing retirement of `mir2llvm-tv/src/llvm.rs`'s 1,390-line text parser) plus precompiled target-neutral `runtime.bc` in [`spike-typed-mir2llvm-ir.md`](/quest/m21/spike-typed-mir2llvm-ir.md), deferring in-process `libLLVM` unless profiling proves subprocess/text I/O exceeds 20% of `moq_wire` build time (rejected: linking `libLLVM` via C API immediately).
