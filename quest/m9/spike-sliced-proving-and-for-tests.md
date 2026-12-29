# [S] Spike --sliced library proving and exclude ForTests.antt from non-test keys

## Goal

1. **Fix `ForTests.antt` cache-key over-invalidation:** exclude `ForTests.antt` files (any path with a `ForTests` module component, matching Rattle's `prover::is_for_tests`) from non-test `contracts`/`theorem` steps and input digests in [`rattle/snek_plan`](/rattle/snek_plan) and [`snek/src/plan.rs`](/snek/src/plan.rs) — while preserving `snek_plan`'s `nothing_is_stale` and `nothing_else_is_read` proofs — so editing a crate's test proofs no longer invalidates its production library and dependents.
2. **Time-boxed `--sliced` library proving spike:** measure Rattle's `--sliced` flag (already used for the 7 stdlib crates in [`rattle/steps.py`](/rattle/steps.py#L155-L156), where library `typing` writes only `"passed\n"` and program `verdict`s link/type-check only reached items) on eligible `snek` library crates, quantifying `.typing` cache disk reduction, `typing` + `verdict` CPU/wall time, and peak RSS before deciding whether to enable `--sliced` in `snek_plan` by default or opt-in.

Non-goals: rewriting the Rust↔`snek_runner` planner architecture (tracked in [`/quest/m12/spike-snek-runner-single-planner.md`](/quest/m12/spike-snek-runner-single-planner.md)), slicing crates that define `extern "Rattle"` items (which Rattle refuses in `compiler/cli/rattle/src/sources.rt`), or changing any crate's MIR semantics.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Pair the clean `ForTests.antt` cache-key fix with a bounded measurement spike on `--sliced` library proving rather than enabling `--sliced` blindly across all crates (rejected: leaving `ForTests.antt` hashed into non-test keys; flipping `--sliced` on globally without measuring `extern "Rattle"` constraints and `verdict` time).

1. **Exclude `ForTests.antt` when `!it.is_tested`:**
   - Rattle's CLI already skips `ForTests.antt` whenever `--tests` is absent (`compiler/cli/rattle/src/sources.rt`), yet [`rattle/snek_plan/src/steps.rt`](/rattle/snek_plan/src/steps.rt) and [`snek/src/plan.rs`](/snek/src/plan.rs) still stage, hash, and pass `--antt` for `ForTests.antt` on non-test builds.
   - Add an `is_for_tests(path)` helper in [`rattle/snek_plan/src/crates.rt`](/rattle/snek_plan/src/crates.rt) (matching Rattle's `prover::is_for_tests`: strip `.antt`, check any `/` segment equals `"ForTests"`) and mirror it in [`snek/src/plan.rs`](/snek/src/plan.rs).
   - Skip `is_for_tests` files in `see`/`name` whenever `!it.is_tested`, update `snek_plan`'s spec/proofs (`nothing_is_stale`, `nothing_else_is_read`), and add a regression test proving that editing `proofs/Invariants/ForTests.antt` leaves non-test library cache keys unchanged while invalidating `prove --tests`.

2. **Time-boxed `--sliced` measurement spike:**
   - Respect Rattle's two soundness/CLI invariants:
     1. A crate defining an `extern "Rattle"` item cannot be sliced (`sources.rt:287`).
     2. A sliced crate can only depend on sliced crates (`bazel/proofs.bzl:231`).
   - Measure cold and warm `typing` + `verdict` CPU time, wall time, peak RSS, and `.theorem`/`.typing` disk footprint across representative large DAGs (`snek_runner`, `kuic_endpoint`, `moq_relay`, `moq_wire`) with and without `--sliced` on eligible non-`extern "Rattle"` library subgraphs.
   - **Go criteria:** ≥20% reduction in combined `.typing` disk footprint or `typing` + `verdict` CPU time with zero `verdict` regressions and byte-identical output MIR. If Go and small enough, wire automatic slicing for eligible libraries into `snek_plan` + `snek/src/plan.rs` (keeping `snek_plan`'s proofs green); otherwise record the measured No-Go numbers in [`quest/m9/README.md`](/quest/m9/README.md) and land only the `ForTests.antt` fix.

3. **Verification (proven vs tested):**
   - **Proven (64-bit Rattle MIR):** `snek_plan`'s `nothing_is_stale` and `nothing_else_is_read` theorems covering the updated step definitions, plus Rattle MIR proofs of any test crates.
   - **Tested only:** `snek/src/plan.rs` parity against `snek_plan`, `ForTests.antt` cache-invalidation tests, `--sliced` benchmarks, and `just ci`.

## Related

- [Spike declarative crate-graph handoff making snek_runner the single proof planner](/quest/m12/spike-snek-runner-single-planner.md) - touches `snek_plan` and `snek/src/plan.rs`; coordinate edits if PR `#650` lands first

## Hosts

- linux
- x86_64 - proves `snek_plan` and runs x86-64 `--sliced` measurements
- aarch64 - verifies ARM64 `snek` parity and `just ci`
