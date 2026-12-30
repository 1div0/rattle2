# [S] Fix mir2llvm-tv lockstep alloca pairing for same-interval multi-leaf locals

## Goal

Fix [`mir2llvm-tv`](/mir2llvm-tv)'s `lockstep::finds_pairs` alloca-to-local pairing heuristic so multi-leaf MIR locals written in the same basic-block interval before a control-flow join (reproduced on `rangemap::cases::act<RangeInclusive<u64>, ..>` on `linux-x64` and `wasm32`) validate without spurious cross-paired refutations, locked by permanent minimized positive and negative `.mir` regression tests while leaving retiring `rattle/rangemap` outside permanent [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml) coverage (omitted on `main`, or `shadow-exempt` once [`full-corpus-mir2llvm-tv-gate.md`](/quest/m12/full-corpus-mir2llvm-tv-gate.md) lands).

Non-goals: weakening `is_paired()`, `renews()`, or `merges()` join proof obligations in the verification pass (`is_learning == false`), or adding frozen shadow port `rattle/rangemap` permanently to [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml) (it retires in [`retire-moq-mux.md`](/quest/m14/retire-wave1/retire-moq-mux.md)).

## Plan

Decided 2026-12-29 (`/quest-import` triage for [`#743`](https://github.com/kixel-ai/snek/issues/743)):
- ✅ Fix the `mir2llvm-tv/src/lockstep.rs` pairing completeness bug and lock it with permanent minimized positive and negative `.mir` regression fixtures while keeping retiring `rangemap` outside permanent `coverage.toml` tables (rejected: closing as `wontfix`, which leaves permanent crates and external `snek tv` users exposed to the same heuristic bug; adding `rangemap` permanently to `coverage.toml`, which conflicts with `retire-moq-mux.md`).

Verified baseline on `main`:
- In [`mir2llvm-tv/src/lockstep.rs:67-105`](/mir2llvm-tv/src/lockstep.rs#L67-L105), [`309-310`](/mir2llvm-tv/src/lockstep.rs#L309-L310), [`402,513,583,980,1039,1148`](/mir2llvm-tv/src/lockstep.rs#L402), and [`mir2llvm-tv/src/walk.rs:742-768`](/mir2llvm-tv/src/walk.rs#L742-L768), `self.interval` only increments at control-flow, call, and memory-mutation boundaries (`changes()`). Multiple MIR locals and LLVM `alloca`s written in the same basic block therefore share identical `(size, time)` entries in `by_times`.
- `finds_pair` ([`mir2llvm-tv/src/lockstep.rs:909-951`](/mir2llvm-tv/src/lockstep.rs#L909-L951)) selects an `alloca` for each 8-byte leaf of a multi-leaf local independently; during the `is_sure = false` pass (`score == 0`, [`lockstep.rs:859,943`](/mir2llvm-tv/src/lockstep.rs#L859)), it takes the first unclaimed `alloca` matching `(size, time)`, allowing parts of distinct locals (e.g., `_7` and `_102` in [`rattle/rangemap/src/cases.rt:105-150`](/rattle/rangemap/src/cases.rt#L105-L150)) to cross-pair before `renews()` ([`lockstep.rs:650-700`](/mir2llvm-tv/src/lockstep.rs#L650-L700)) introduces fresh join unknowns.

Implementation steps:

1. **Reproduce and confirm exact mispaired allocas on `rattle/rangemap`:**
   - Run `just tv rattle/rangemap` (with a temporary local table entry in `mir2llvm-tv/coverage.toml`) on both `linux-x64` and `wasm32` to reproduce the `rangemap::cases::act<RangeInclusive<u64>, ..>` refutation and inspect the chosen alloca pairing for `_7` and `_102` across branch joins.

2. **Fix pairing discovery strictly inside the learning pass ([`mir2llvm-tv/src/lockstep.rs`](/mir2llvm-tv/src/lockstep.rs), [`mir2llvm-tv/src/walk.rs`](/mir2llvm-tv/src/walk.rs)):**
   - Disambiguate same-interval multi-leaf local/alloca pairs inside `finds_pairs` / `finds_pair` (e.g., tracking intra-interval statement-step / write-order timestamps or matching all parts of a multi-leaf local consistently by value/write-sequence correlation rather than picking the first zero-score leaf independently).
   - **Soundness invariant:** do **not** weaken `is_paired()`, `renews()`, or `merges()` verification obligations when `is_learning == false`; the verification pass must still prove every paired alloca matches its MIR local on every incoming branch.

3. **Add permanent minimized positive and negative regression tests:**
   - Add a permanent minimized `.mir` regression fixture in `mir2llvm-tv/tests/` (and register it in [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml) if fixture-listed) reproducing two multi-leaf locals written in the same basic-block interval before a join, tested on both `linux-x64` and `wasm32`. Do **not** rely solely on `rattle/rangemap` as the permanent test because `rangemap` retires in [`retire-moq-mux.md`](/quest/m14/retire-wave1/retire-moq-mux.md).
   - Add a negative control in [`mir2llvm-tv/tests/controls.rs`](/mir2llvm-tv/tests/controls.rs) mutating one branch arm's store to a swapped/corrupted alloca or wrong leaf value and confirming `mir2llvm-tv` still refutes it with a solver counterexample.

4. **Verification (proven vs validated vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged.
   - **SMT-validated:** Confirm `just tv rattle/rangemap` passes on both `linux-x64` and `wasm32` (then revert the temporary `rangemap` table entry in `coverage.toml` so retiring `rangemap` stays omitted on `main` / `shadow-exempt` after PR `#739`), and confirm the new minimized `.mir` fixture validates on both `linux-x64` and `wasm32`.
   - **Tested only:** Negative control refutation, solver orchestration, and full `just tv` / `just ci`.

## Closes

- [mir2llvm-tv: refutes rangemap::cases::act, apparently by pairing a local with the wrong alloca](https://github.com/kixel-ai/snek/issues/743)

## Related

- [Retire moq_mux_core and moq_jitter shadow ports after moq graduation](/quest/m14/retire-wave1/retire-moq-mux.md) - retires `rattle/rangemap`, so permanent regression coverage must live in a minimized `.mir` fixture
- [Expand mir2llvm-tv gate to all permanent crates with fail-closed coverage](/quest/m12/full-corpus-mir2llvm-tv-gate.md) - adds `shadow-exempt` tracking for retiring shadow ports including `rangemap`

## Hosts

- linux - runs `mir2llvm-tv` (`nix develop .#tv` with Z3 and Bitwuzla) and `just ci`
