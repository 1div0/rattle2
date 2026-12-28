# [M] Add two-tier differential MIR fuzzer across interpreter, mir2llvm -O0/-O3, mir2rs, and mir2llvm-tv

## Goal

Build a deterministic, seeded, auto-shrinking two-tier differential fuzzer that catches the three failure classes `mir2llvm-tv` alone cannot detect:

1. **LLVM `opt -O3`/`-Oz` and `llc` miscompilations** (filling the post-`-O0` gap where Alive2 failed empirically in `17ec06edbe`),
2. **Bugs in the unproved [`rattle/mirtext`](/rattle/mirtext) + [`rattle-ir`](/rattle-ir) seam** (shared by both `mir2llvm` and `mir2llvm-tv`), and
3. **Hand-transcription bugs in `mir2llvm-tv`'s own MIR/LLVM semantic models** ([`source.rs`](/mir2llvm-tv/src/source.rs), [`target.rs`](/mir2llvm-tv/src/target.rs)).

Structure it as two cheap, complementary tiers:
- **Tier 1 (cross-platform `.mir` fuzzer, in `just ci`):** generates random valid, well-typed, terminating `.mir` programs and asserts exact agreement across **`mir2llvm -O0` (ASan + `--checked`) == `mir2llvm -O3` (`Facts::ALL`) == `mir2rs` (debug/release) == `mir2llvm-tv`** (both 64-bit host and `wasm32` where valid).
- **Tier 2 (Linux `.rt -> mirtext -> interpret` fuzzer, bounded Linux gate + on-demand `just fuzz-mir`):** generates random safe `.rt` programs, compiles via `rattle --unproved` → `mirtext slice` → [`rattle/interpret`](/rattle/interpret/src/run.rt), and checks exact output equality against `mir2llvm -O0`, `mir2llvm -O3`, `mir2rs`, and `mir2llvm-tv` — testing the real Rattle interpreter oracle end-to-end.

Non-goals: unbounded/flaky random runs in `just ci` (CI uses fixed deterministic seeds with a hard CPU budget), replacing `mir2llvm-tv`, or reviving Alive2.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Two-tier differential fuzzer (fast deterministic `.mir` fuzzer in `just ci` + Linux `.rt -> mirtext -> interpret` fuzzer covering the unproved `mirtext`/`rattle-ir` seam), with strict CI time budgets (rejected: `.rt`-only fuzzer; `.mir`-only fuzzer that leaves `mirtext` uncovered; unbounded CI fuzzing).
- ✅ Any real divergence found during bring-up is minimized via built-in shrinking and promoted to a permanent minimal regression fixture in `mir2llvm/tests/` and `mir2llvm-tv/tests/`.

Implementation steps:

1. **Tier 1: Seeded `.mir` generator, harness, and shrinker (new workspace test/tool crate or `mir2llvm` test harness):**
   - Generate valid, terminating `.mir` programs parameterized by a `u64` seed, with targeted generators for high-risk codegen corners:
     - All integer widths (`u8..u128`, `i8..i128`, `usize`/`isize`), wrapping/saturating/strict ops (guarded by preconditions or bounded ranges so strict ops never UB on 64-bit, while also generating deliberately overflowing inputs on `wasm32` to verify exact trap behavior), shifts, rotates, funnel shifts, div/rem edge cases (`MIN / -1`, `0`), widening/overflowing ops.
     - Composite layouts: nested structs, multi-variant enums with niches and unaligned tags, `[T; N]` arrays, `MaybeUninit`/padding bytes, `Storage` stack locals with aliasing pointers (`load`/`store`/`unaligned`), bulk `copy`/`copy_nonoverlapping`/`fill`/`compare_bytes`.
     - Control flow & polymorphism: bounded loops (`exit`), dense/sparse `switch`, `dyn` trait tables (`with_witness`, `table_pointer`, `size_from`/`align_from`, `is_same`), indirect function pointers.
     - Floats (`f32`/`f64`, NaN/subnormal/`-0.0`/rounding/casts) and `Simd` vectors (lane ops, shuffles, swizzles, bitmasks, folds).
     - **Deterministic outputs only:** because MIR leaves NaN payload bits and padding/`MaybeUninit` bytes unspecified (so `-O0`, `-O3`, `mir2rs`, and `interpret` may validly return different NaN bit patterns or padding bytes), every generated function in both Tier 1 and Tier 2 MUST canonicalize floats (`Unary::Canonical` / explicit NaN normalization) before hashing or returning their bits and MUST only output initialized scalar/packed-byte values (never raw struct padding or `MaybeUninit` bytes).
   - Compile each generated batch into **one** combined module per seed batch (amortizing `opt`/`llc`/`rustc` startup cost so 100–200 generated functions compile and execute in a few seconds instead of spawning LLVM per function!).
   - Cross-check every function:
     - `mir2llvm-tv` must return `Validated` (catching `mir2llvm` and `mir2llvm-tv` mismatches).
     - `mir2llvm -O0` (with `--checked` + ASan) vs `mir2llvm -O3` (`Facts::ALL`) vs `mir2rs` must produce byte-identical outputs on deterministic edge-case + PRNG inputs.
     - On `wasm32` (when Node/wasm tools are available), `mir2llvm wasm32 -O3` must match on defined inputs and trap cleanly on overflowing 32-bit strict inputs.
   - Include a delta-shrinker that reduces any failing seed to a minimal standalone `.mir` + input vector.

2. **Tier 2: Seeded `.rt -> mirtext -> interpret` differential harness (Linux proving hosts):**
   - Generate valid, terminating `.rt` modules covering the same surface constructs (structs/enums/niches, generics, `dyn`, loops, slices, arrays, integers/128-bit, floats, `Simd`, atomics), exporting `pub fn f(input: &[u8]) -> u64` entrypoints matching [`rattle/interpret/src/run.rt`](/rattle/interpret/src/run.rt#L16-L39).
   - Batch multiple generated functions into a single crate compiled once with `rattle --unproved` → `mirtext` → `rattle/interpret` (ground-truth oracle), then run the exact same inputs through `mir2llvm -O0`, `mir2llvm -O3` (`Facts::ALL`), `mir2rs`, and `mir2llvm-tv`.
   - Expose `--seeds N` and `--minutes M` CLI knobs via `just fuzz-mir` for deep local/overnight fuzzing campaigns.

3. **Cheap, deterministic CI gates ([`quest.toml`](/quest.toml), [`just/llvm.just`](/just/llvm.just), [`docs/testing.md`](/docs/testing.md)):**
   - Add `[tests.mir2llvm-fuzz]` (`tier = "gate"`, path-scoped to `mir2llvm/src/**`, `mir2llvm-tv/**`, `mir2rs/src/**`, `rattle-ir/**`, `rattle-lower/**`, and the fuzzer itself): runs a fixed small deterministic Tier 1 seed batch targeted at **`<= 10–15s` CPU** (batched into 1–2 LLVM compilations).
   - Add `[tests.mir2llvm-fuzz-rt]` (Linux-only path-scoped gate watching `rattle/mirtext/**`, `rattle/interpret/**`, `rattle-ir/**`, `rattle-lower/**`, `mir2llvm/src/**`, `mir2llvm-tv/**`, `mir2rs/**`, `mir2rs-rt/**`, `snek.toml`, and the Tier 2 generator so every oracle, backend, and pinned Rattle bump invalidates the cache): runs a fixed small deterministic Tier 2 `.rt` batch against `rattle/interpret` targeted at **`<= 15–20s` CPU**.
   - Document clearly in [`docs/testing.md`](/docs/testing.md) and [`docs/mir2llvm.md`](/docs/mir2llvm.md) that differential fuzzing is **testing** (strengthening confidence in `mirtext`, `opt -O3`, `llc`, and `mir2llvm-tv` models), never a formal proof.

## Related

- [Validate raw-pointer atomic fetch and add UF float negative controls in mir2llvm-tv](/quest/m12/mir2llvm-tv-ptr-atomics-and-float-controls.md) - complements Tier 1/2 float & atomic fuzzing with SMT checking
- [Validate 64-bit targets, feature-gated SIMD IR, and units.rs splitting in mir2llvm-tv](/quest/m12/mir2llvm-tv-arm64-features-and-units.md) - covers multi-target and multi-CGU validation
- [Expand mir2llvm-tv shipping crate coverage and add optional snek tv CLI](/quest/m12/mir2llvm-tv-shipping-coverage-and-snek-tv.md) - real-crate coverage beside synthetic fuzzing

## Hosts

- linux - runs both Tier 1 (`.mir`) and Tier 2 (`.rt -> mirtext -> interpret`) differential fuzzers and `mir2llvm-tv`
- macos - runs Tier 1 (`.mir`) differential fuzzer
