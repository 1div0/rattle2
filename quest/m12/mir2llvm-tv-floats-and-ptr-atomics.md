# [M] Add bit-exact IEEE-754 float validation and raw-pointer atomic fetch rules to mir2llvm-tv

## Goal

Close the two remaining IR-level semantic blind spots inside [`mir2llvm-tv`](/mir2llvm-tv):

1. **Bit-exact IEEE-754 floating-point validation (`QF_FP` / `QF_FPBV`):** replace uninterpreted-function float modeling ([`mir2llvm-tv/src/smt.rs`](/mir2llvm-tv/src/smt.rs#L344-L366)) with real SMT-LIB `FloatingPoint` bit-exact semantics (using pinned Bitwuzla `0.10.0` and Z3 `5.4.1`) for goals that contain float terms, validating arithmetic, comparisons (`oeq`/`une`/`olt`/`ole`/`ogt`/`oge`/`uno`), `abs`/`neg`/`copysign`, NaN canonicalization (`Unary::Canonical`, `Rvalue::ChooseBits`), `min`/`max`, float↔int casts, `sqrt`, `fma`, and `to_whole` roundings (`roundeven`, `trunc`, `floor`, `ceil`, `round`).
2. **Raw-pointer atomic fetch validation:** add lockstep + target rules in [`mir2llvm-tv/src/lockstep.rs`](/mir2llvm-tv/src/lockstep.rs#L1636-L1680) and [`target.rs`](/mir2llvm-tv/src/target.rs) for byte-offset atomic RMW operations on `Type::RawPointer` (lowered in [`mir2llvm/src/intrinsic.rs`](/mir2llvm/src/intrinsic.rs#L207-L214) and [`L516-L525`](/mir2llvm/src/intrinsic.rs#L516-L525)), and add [`mir2llvm/tests/pointers.mir`](/mir2llvm/tests/pointers.mir) to [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml).

Non-goals: proving IEEE-754 hardware compliance of target CPUs or caller FP control-word setup (round-to-nearest-even without FTZ/DAZ remains a documented caller contract in [`mir2llvm/src/lib.rs`](/mir2llvm/src/lib.rs#L14-L17)), or modeling `frem`/`fmod` in `QF_FP` (SMT-LIB `fp.rem` is IEEE `remainder`, not C `fmod`, so `Float::Rem` stays explicitly documented as UF or separate congruence check rather than mis-encoded!).

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Add bit-exact IEEE-754 `QF_FP` float validation and raw-pointer atomic fetch rules to `mir2llvm-tv`, keeping CI cheap by emitting `FloatingPoint` terms **only** for goals that actually touch floats (so all integer-only obligations stay pure `QF_BV` with zero overhead) (rejected: leaving floats uninterpreted; forcing `QF_FPBV` logic on integer-only queries).

Implementation steps:

1. **Selective `QF_FP` / `QF_FPBV` encoding ([`mir2llvm-tv/src/smt.rs`](/mir2llvm-tv/src/smt.rs), [`source.rs`](/mir2llvm-tv/src/source.rs), [`target.rs`](/mir2llvm-tv/src/target.rs)):**
   - Keep pure `QF_BV` / existing encoding for all goals with no `Node::Float` or float-rounding `Node::Unknown` terms.
   - For goals containing float terms, convert 32-bit/64-bit bitvectors to `(_ FloatingPoint 8 24)` / `(_ FloatingPoint 11 53)` via `(_ to_fp 8 24)` / `(_ to_fp 11 53)` and encode:
     - `Add`/`Sub`/`Mul`/`Div`/`MulAdd`/`Sqrt` with `RNE` rounding (`fp.add`, `fp.sub`, `fp.mul`, `fp.div`, `fp.fma`, `fp.sqrt`).
     - `Equal`/`Less`/`LessOrEqual`/`IsNan` via `fp.eq`, `fp.lt`, `fp.leq`, `fp.isNaN` (matching LLVM `oeq`/`une`/`olt`/`ole`/`ogt`/`oge`/`uno` and Rattle MIR comparison rules, including `-0.0 == +0.0` and NaN ordering).
     - `OfSigned`/`OfUnsigned`/`Convert`/`ToSigned`/`ToUnsigned` (`to_fp`, `to_fp_unsigned`, `fp.to_sbv RTZ`, `fp.to_ubv RTZ`) and `fits_float` bounds checks (exact finite in-range check before `fptosi`/`fptoui`, catching off-by-one `2^31`/`2^63` boundary bugs!).
     - `ToWhole` roundings via `fp.roundToIntegral` with exact SMT-LIB rounding modes (`RTZ`, `RTN`, `RTP`, `RNA`, `RNE`).
     - **Important soundness detail on NaN payloads & `frem`:**
       - For `Mode::Strict` / `Mode::AnyNan` float ops and `ChooseBits`, model non-deterministic NaN payload choice accurately (when a result is NaN, MIR allows any quiet/arbitrary NaN per Rattle's `logic/semantics`, whereas `Unary::Canonical` pins the exact canonical NaN bit pattern `0x7FC0_0000` / `0x7FF8_0000_0000_0000`). Do **not** conflate `Float::Rem` (C `fmod` / LLVM `frem`) with SMT-LIB `fp.rem` (IEEE `remainder`, which rounds quotient to nearest even instead of toward zero); keep `Float::Rem` as an uninterpreted function and document that exception explicitly.
   - Verify Bitwuzla `0.10.0` + Z3 `5.4.1` solve time on `wide.mir`, `mir2llvm_wide`, `moq_jitter`, and `comb` (confirming `just tv` stays fast and never silently falls back to UF on timeout; report any timeout loudly).

2. **Negative controls for float semantics ([`mir2llvm-tv/tests/controls.rs`](/mir2llvm-tv/tests/controls.rs)):**
   - Add fault-injected controls that the old uninterpreted-function encoding **could not** catch:
     - Replacing `fcmp oeq` with `fcmp ueq` (NaN equality) or `olt` with `ult`.
     - Replacing `llvm.roundeven` with `llvm.round` (ties-to-even vs ties-away).
     - Dropping NaN canonicalization (`Canonical`) or mis-encoding `min`/`max` when one operand is NaN or `-0.0` vs `+0.0`.
     - Missing/wrong float-to-int range check on `wasm32` (`2^31` / `-2^31 - 1` / NaN boundary).

3. **Raw-pointer atomic fetch rule ([`mir2llvm-tv/src/lockstep.rs`](/mir2llvm-tv/src/lockstep.rs#L1636-L1748), [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml)):**
   - In `Walk::intrinsic`, handle `Intrinsic::Fetch(op, order)` when the atomic type is `Type::RawPointer`: MIR passes a `usize` byte delta (`mir2llvm/src/intrinsic.rs:207-214`), and LLVM emits `atomicrmw <op> ptr %at, i{word} %delta <order>` followed by `inttoptr` / word-typed result matching `pointers.mir`.
   - Add [`mir2llvm/tests/pointers.mir`](/mir2llvm/tests/pointers.mir) to [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml) (for both `x86_64-linux` and `wasm32`, respecting 32-bit pointer width).
   - Add negative controls catching wrong byte-delta width, wrong `atomicrmw` op (`sub` vs `add`), or weaker ordering on raw-pointer atomics.

4. **Documentation ([`docs/mir2llvm.md`](/docs/mir2llvm.md#each-function-against-its-mir), [`mir2llvm-tv/src/lib.rs`](/mir2llvm-tv/src/lib.rs)):**
   - Update the float and raw-pointer-atomic rows in `docs/mir2llvm.md` and `mir2llvm-tv/src/lib.rs` to reflect bit-exact `QF_FP` validation (explicitly noting the `frem` UF exception and caller RNE/no-FTZ-DAZ assumption) and raw-pointer atomic coverage.

## Related

- [Lower Order::Relaxed and ordered fences in mir2llvm, mir2rs, and mir2llvm-tv](/quest/m21/lower-relaxed-atomics-and-fences.md) - touches atomic ordering rules in `lockstep.rs`
- [Add two-tier differential MIR fuzzer across interpreter, mir2llvm -O0/-O3, mir2rs, and mir2llvm-tv](/quest/m12/mir2llvm-differential-fuzzer.md) - exercises float and atomic edge cases differentially against Rattle's interpreter

## Hosts

- linux - runs `mir2llvm-tv` (`nix develop .#tv` with Bitwuzla 0.10 and Z3 5.4) and `just ci`
