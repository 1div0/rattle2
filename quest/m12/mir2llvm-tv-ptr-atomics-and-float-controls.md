# [S] Validate raw-pointer atomic fetch and add UF float negative controls in mir2llvm-tv

## Goal

Close the remaining unvalidated atomic construct in [`mir2llvm-tv`](/mir2llvm-tv) and verify via explicit negative controls that `mir2llvm-tv`'s existing uninterpreted-function (UF) float model catches real float mis-lowerings:

1. **Raw-pointer atomic fetch validation:** add lockstep + target rules in [`mir2llvm-tv/src/lockstep.rs`](/mir2llvm-tv/src/lockstep.rs#L1636-L1748) for byte-offset atomic RMW operations on `Type::RawPointer` (lowered in [`mir2llvm/src/intrinsic.rs`](/mir2llvm/src/intrinsic.rs#L207-L214) and [`L516-L525`](/mir2llvm/src/intrinsic.rs#L516-L525)), and add [`mir2llvm/tests/pointers.mir`](/mir2llvm/tests/pointers.mir) to [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml).
2. **UF float negative controls & `fits_float` boundary checks:** add explicit negative controls in [`mir2llvm-tv/tests/controls.rs`](/mir2llvm-tv/tests/controls.rs) confirming the existing UF encoding and strict LLVM parser already refuse/refute real float bugs (`fcmp oeq`→`ueq`, `olt`→`ult`, `llvm.roundeven`→`llvm.round`, dropped `Canonical`, swapped `min`/`max` NaN selection), plus direct IEEE-754 boundary tests on [`Term::fits_float`](/mir2llvm-tv/src/term.rs#L880-L895) (`-2^(n-1)`, `2^(n-1)`, `2^n`, NaN, `-0.0`).

Non-goals: adding a second `QF_FP` / `QF_FPBV` float encoding to `mir2llvm-tv` (rejected after review verified UF is strictly stronger for operator congruence per [`mir2llvm-tv/src/smt.rs`](/mir2llvm-tv/src/smt.rs#L337) and already refuses/refutes the float mis-lowerings above, with zero refused or unsettled float functions in [`docs/mir2llvm.md`](/docs/mir2llvm.md#each-function-against-its-mir)), or proving caller FP control-word setup (round-to-nearest-even without FTZ/DAZ remains a documented caller contract in [`mir2llvm/src/lib.rs`](/mir2llvm/src/lib.rs#L14-L17)).

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`; refined in PR `#630` review):
- ✅ Add raw-pointer atomic fetch validation (`pointers.mir`) and explicit UF float negative controls + `fits_float` boundary unit tests, keeping CI fast and avoiding redundant `QF_FP` solver machinery (rejected: building a parallel `QF_FP` float encoding when UF is strictly stronger for congruence and already catches the target mistakes; leaving raw-pointer atomic fetch unvalidated).

Implementation steps:

1. **Raw-pointer atomic fetch rule ([`mir2llvm-tv/src/lockstep.rs`](/mir2llvm-tv/src/lockstep.rs#L1636-L1748), [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml)):**
   - In `Walk::intrinsic`, handle `Intrinsic::Fetch(op, order)` when the atomic type is `Type::RawPointer`: MIR passes a `usize` byte delta (`mir2llvm/src/intrinsic.rs:207-214`), and LLVM emits `atomicrmw <op> ptr %at, i{word} %delta <order>` with word-typed result converted back to pointer matching `pointers.mir`.
   - Add [`mir2llvm/tests/pointers.mir`](/mir2llvm/tests/pointers.mir) to [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml) (for `x86_64-linux` and `wasm32`, respecting 32-bit pointer width).
   - Add negative controls in [`mir2llvm-tv/tests/controls.rs`](/mir2llvm-tv/tests/controls.rs) catching wrong byte-delta width, wrong `atomicrmw` op (`sub` vs `add`), or weaker ordering on raw-pointer atomics.

2. **UF float negative controls & `fits_float` boundary checks ([`mir2llvm-tv/tests/controls.rs`](/mir2llvm-tv/tests/controls.rs), [`mir2llvm-tv/tests/terms.rs`](/mir2llvm-tv/tests/terms.rs)):**
   - Add fault-injected controls in `controls.rs` verifying the existing parser/UF checker rejects:
     - `fcmp oeq` → `fcmp ueq` and `fcmp olt` → `fcmp ult` (parser refusal in [`llvm.rs:207-216`](/mir2llvm-tv/src/llvm.rs#L207-L216)).
     - `llvm.roundeven` → `llvm.round` (distinct UF symbols refuted by solvers).
     - Dropping `Unary::Canonical` NaN normalization (compares `pick(is_nan, nan, a)` with `a`).
     - Swapping NaN preference in `Binary::Min` / `Binary::Max`.
   - Add concrete boundary unit tests verifying [`Terms::fits_float`](/mir2llvm-tv/src/term.rs#L880-L895) encodes exact IEEE-754 bounds for `f32`/`f64` → signed/unsigned integers (`i8..i128`, `u8..u128`), complementing the differential fuzzer for semantic float edge cases.

3. **Documentation ([`docs/mir2llvm.md`](/docs/mir2llvm.md#each-function-against-its-mir)):**
   - Update the raw-pointer atomic row in `docs/mir2llvm.md` to reflect `mir2llvm-tv` validation of `pointers.mir` (removing "has no rule for it") while keeping the honest UF float scope statement intact.

## Related

- [Lower Order::Relaxed and ordered fences in mir2llvm, mir2rs, and mir2llvm-tv](/quest/m21/lower-relaxed-atomics-and-fences.md) - touches atomic ordering rules in `lockstep.rs`
- [Add two-tier differential MIR fuzzer across interpreter, mir2llvm -O0/-O3, mir2rs, and mir2llvm-tv](/quest/m12/mir2llvm-differential-fuzzer.md) - exercises IEEE-754 float edge cases differentially against Rattle's interpreter

## Hosts

- linux - runs `mir2llvm-tv` (`nix develop .#tv` with Z3 and Bitwuzla) and `just ci`
