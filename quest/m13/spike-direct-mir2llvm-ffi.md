# [M] Spike direct mir2llvm FFI trampolines over pre-proved ffi_runtime

## Goal

Run a time-boxed spike proving whether `mir2llvm` can emit C and CPython FFI entrypoints directly from a crate's `LoweredUnit` plus pre-proved [`rattle/ffi_runtime`](/rattle/ffi_runtime) MIR — validated by [`mir2llvm-tv`](/mir2llvm-tv) — without generating and re-proving per-language `.rt` glue crates (`slab_c`, `slab_py`, `slab_pyraw`), and deliver a concrete go/no-go decision before cutting over `snek-ffi` or revising [`VISION.md`](/VISION.md).

Non-goals: deleting [`snek-ffi/src/rattle/`](/snek-ffi/src/rattle) or the 37 existing glue crates in this spike, revising [`VISION.md`](/VISION.md) before empirical results are in, implementing Kotlin/Node/async `m18` bindings in the spike, or claiming Rattle MIR proofs over LLVM lowering or CPython's C ABI.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Spike direct `mir2llvm` trampolines over pre-proved `ffi_runtime` + `mir2llvm-tv` on `slab` (C and CPython), and revise [`VISION.md`](/VISION.md) only if the spike beats generated `.rt` glue crates on build speed, complexity, and validation coverage (rejected: keeping generated `.rt` glue crates unquestioned despite 37 glue dirs, 100k+ generated `.rt` lines per library, 18–66 unproved `imports.axioms`, and AnTT's 3,000-function crate ceiling ahead of `m18`).

Spike plan (time-boxed, bounded to `slab`):

1. **Direct C and CPython entrypoint emission over pre-proved `ffi_runtime`:**
   - Prototype an experimental emitter path (gated behind a test/example or opt-in flag so existing `snek ffi` stays green) that consumes `slab`'s [`LoweredUnit`](/rattle-lower/src/mono.rs) and the pre-proved [`rattle/ffi_runtime`](/rattle/ffi_runtime) (and [`rattle/cpython_glue`](/rattle/cpython_glue) / `cpython_values` where generic) MIR packages directly.
   - Emit thin C ABI entrypoints (matching [`snek-ffi/src/header.rs`](/snek-ffi/src/header.rs) for `slab.h`) and CPython `abi3` entrypoints/tables directly in `mir2llvm` without generating `slab_c`, `slab_py`, or `slab_pyraw` `.rt` files or running Rattle/AnTT on generated glue.
   - Keep `ffi_runtime`'s handle/borrow/exclusivity state machine proven in Rattle (compiled once, called by the thin per-export trampolines).

2. **Correctness, safety, and `mir2llvm-tv` validation:**
   - Run the existing `slab` C replay, misuse/handle-lifetime, and AddressSanitizer suites ([`snek-ffi/test.sh`](/snek-ffi/test.sh)) and `slab` Python replay + misuse suites against the direct-emitted shared libraries.
   - Test validating the direct C trampolines in [`mir2llvm-tv`](/mir2llvm-tv) against `slab`'s `LoweredUnit` + `ffi_runtime` MIR (checking handle reservation/release, null-handle aborts, slice guards, and argument/result marshaling before `opt`). State explicitly what is **proven** (`slab` and `ffi_runtime` 64-bit MIR), **SMT-validated** (direct C trampolines + bodies before `opt`), and **tested only** (CPython tables/trampolines, `opt`/`llc`, C/Python callers).

3. **Benchmark and go/no-go decision record:**
   - Measure and record in [`docs/snek-ffi.md`](/docs/snek-ffi.md) (or a short spike note linked from [`quest/m13/README.md`](/quest/m13/README.md)):
     - Edit-to-shared-lib CPU and wall time vs current `snek ffi` → `snek prove` → `snek c` (`slab_c` + `slab_py`).
     - Shared library code size (`.so`/`.dylib`) and microbenchmark call latency (`swole`/bench) vs generated `.rt` glue.
     - Estimated LOC deleted (comparing against the 7,670 lines in `snek-ffi/src/rattle/` + `snek/src/glue.rs` + 37 glue dirs) and impact on `m18`'s async `moq-ffi` function count vs AnTT's 3,000-function ceiling.
   - Exit criteria for **Go** (follow-up cutover quest + `VISION.md` update): all `slab` C + Python replay/misuse/ASan tests pass, `mir2llvm-tv` validates the direct C trampolines without weakening its allowlist, build latency drops by ≥5×, and runtime call latency stays within 5% of generated `.rt` glue.

## Related

- [Validate C Binding (crossing.rs) and web (web.rs) export shims in mir2llvm-tv](/quest/m12/mir2llvm-tv-crossing-and-web-shims.md) - establishes `mir2llvm-tv` validation patterns for boundary shims
- [Link foreign Rust staticlib drivers behind Rattle FFI facades in snek ffi](/quest/m18/ffi-foreign-drivers.md) - major `m18` consumer that benefits if generated glue crates are eliminated
- [Async tasks, cancellation dispatch, and fork safety in snek ffi](/quest/m18/ffi-async-and-fork.md) - major `m18` consumer at risk of AnTT's 3,000-function crate ceiling

## Hosts

- linux - runs `mir2llvm-tv`, ASan C/Python suites, and `just ci`
