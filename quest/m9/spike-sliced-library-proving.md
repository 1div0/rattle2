# [S] Spike --sliced library proving in snek

## Goal

Run a time-boxed spike measuring Rattle's `--sliced` flag (already used for the 7 stdlib crates in [`rattle/steps.py`](/rattle/steps.py#L155-L156), where library `typing` writes only `"passed\n"` and program `verdict`s link and type-check only reached items) across eligible `snek` library crates, quantifying `.typing` cache disk reduction, `typing` + `verdict` CPU/wall time, and peak RSS, and either enable automatic slicing for eligible libraries if Go criteria pass or record a measured No-Go decision.

Non-goals: rewriting the Rust↔`snek_runner` planner architecture (tracked in [`/quest/m12/spike-snek-runner-single-planner.md`](/quest/m12/spike-snek-runner-single-planner.md)), adding `ForTests.antt` cache-key filtering before any crate in `snek` uses `ForTests.antt`, slicing crates that define `extern "Rattle"` items (which Rattle refuses in `compiler/cli/rattle/src/sources.rt`), or changing any crate's MIR semantics.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`, refined in PR `#660` round-1 review):
- ✅ Run a bounded measurement spike on `--sliced` library proving before touching the proven planner by default, and drop speculative `ForTests.antt` cache-key plumbing until a real crate uses `ForTests.antt` (rejected: enabling `--sliced` globally without measuring `extern "Rattle"` constraints and `verdict` cost; modifying `rattle/snek_plan` for `ForTests.antt` with zero consumers).

1. **Time-boxed `--sliced` measurement spike:**
   - Respect Rattle's two CLI/soundness invariants:
     1. A crate defining an `extern "Rattle"` item cannot be sliced (`compiler/cli/rattle/src/sources.rt`).
     2. A sliced crate can only depend on sliced crates (`bazel/proofs.bzl`).
   - Measure cold and warm `typing` + `verdict` CPU time, wall time, peak RSS, and `.theorem`/`.typing` disk footprint across representative large DAGs (`snek_runner`, `kuic_endpoint`, `moq_relay`, `moq_wire`) with and without `--sliced` on eligible non-`extern "Rattle"` library subgraphs.
   - **Go criteria:** ≥20% reduction in combined `.typing` disk footprint or `typing` + `verdict` CPU time with zero `verdict` regressions and byte-identical output MIR.

2. **If Go, wire `--sliced` across the ledger and planner (else record No-Go):**
   - If the spike fails Go criteria, record the measured numbers in [`quest/m9/README.md`](/quest/m9/README.md) and close the quest without modifying the proven kernel.
   - If the spike meets Go criteria, wire `--sliced` for eligible library crates across all required allowlists and planners:
     - Add `"--sliced"` to `OPTIONS` in [`snek/src/ledger.rs`](/snek/src/ledger.rs) and `is_setting` / `is_known` in [`rattle/snek_ledger/src/command.rt`](/rattle/snek_ledger/src/command.rt) (updating `rattle/snek_ledger`'s specs and proofs).
     - Update [`rattle/snek_plan/src/steps.rt`](/rattle/snek_plan/src/steps.rt) (preserving `nothing_is_stale` and `nothing_else_is_read`) and [`snek/src/plan.rs`](/snek/src/plan.rs) so eligible libraries pass `--sliced` to `theorem` and `typing`, and verify `rattle/snek_runner` / `rattle/test_runner.sh` parity.

3. **Verification (proven vs tested):**
   - **Proven (64-bit Rattle MIR):** if Go, `snek_ledger`'s command-validation proofs and `snek_plan`'s `nothing_is_stale` / `nothing_else_is_read` theorems, plus Rattle MIR proofs of every exercised crate.
   - **Tested only:** `--sliced` benchmarks, byte-for-byte MIR identity checks, `snek/src/plan.rs` parity against `snek_plan`, and `just ci`.

## Related

- [Spike declarative crate-graph handoff making snek_runner the single proof planner](/quest/m12/spike-snek-runner-single-planner.md) - touches `snek_plan` and `snek/src/plan.rs`; coordinate edits if PR `#650` lands first

## Hosts

- linux
- x86_64 - runs x86-64 `--sliced` measurements and proves `snek_ledger`/`snek_plan` if Go
- aarch64 - verifies ARM64 `snek` parity and `just ci`
