# [S] Accept -O3 diagnostic flags in proven snek_plan and gate runner tests

## Goal

Extend proven [`rattle/snek_plan`](/rattle/snek_plan) so `snek_runner` accepts `-O3 --whole-program` program verdicts carrying `--notes` and/or `--no-fallback` (in the canonical order emitted by `Plan::o3_flags`) while continuing to reject unknown, reordered, or non-`-O3` diagnostic flags, and gate both positive and negative runner regression tests in [`snek/src/runner/test.rs`](/snek/src/runner/test.rs).

Non-goals: loosening `snek_plan` with a blanket "ignore extra flags" rule, compiling `-O3` programs twice in a separate unclaimed diagnostic step, or refactoring `snek_runner`'s wire protocol (tracked in [`unify-snek-runner-and-retire-rust-decider.md`](/quest/m12/unify-snek-runner-and-retire-rust-decider.md)).

## Plan

Decided 2026-12-29 (`/quest-import` triage for [`#721`](https://github.com/kixel-ai/snek/issues/721)):
- ✅ Extend proven `rattle/snek_plan`'s `Making::Fast` specification and `is_program` check to explicitly accept the already-whitelisted `--notes` and `--no-fallback` flags on `-O3 --whole-program` verdicts, and add gated regression tests in `snek/src/runner/test.rs` (rejected: running diagnostic flags outside the proven claim, which compiles twice or downgrades `--no-fallback`; folding a broken CLI flag into the `[M]` `unify-snek-runner-and-retire-rust-decider.md` refactor).

Verified baseline on `main`:
- Commit `06882a8e8` added `--notes` and `--no-fallback` to `Plan::o3_flags` / `o3_diagnostics` ([`snek/src/plan.rs:719-734`](/snek/src/plan.rs#L719-L734), [`1685-1693`](/snek/src/plan.rs#L1685-L1693)), Rust's ledger allowlist ([`snek/src/ledger.rs:467-468`](/snek/src/ledger.rs#L467-L468)), Rattle's `snek_ledger` ([`rattle/snek_ledger/src/command.rt:36-37,113-114`](/rattle/snek_ledger/src/command.rt#L36-L37), [`rattle/snek_ledger/specs/Commands.antt:15,37`](/rattle/snek_ledger/specs/Commands.antt#L15)), and [`rattle/test.sh:266-282`](/rattle/test.sh#L266-L282) (`"first notes run"`), but did not update `rattle/snek_plan`.
- [`rattle/snek_plan/src/steps.rt:27-34,406-420`](/rattle/snek_plan/src/steps.rt#L27-L34) and [`rattle/snek_plan/specs/Steps.antt:255-263`](/rattle/snek_plan/specs/Steps.antt#L255-L263) only emit `-O3 --whole-program` for `Making::Fast`.
- [`rattle/snek_plan/src/covers.rt:160-199`](/rattle/snek_plan/src/covers.rt#L160-L199) (`is_program`) only accepts `left == 4`, `Making::Executable`, or `Making::Fast`, causing the native runner to return `Verdict::Wrong` at [`snek/src/runner.rs:507-513`](/snek/src/runner.rs#L507-L513).

Implementation steps:

1. **Extend `Making::Fast` in [`rattle/snek_plan`](/rattle/snek_plan):**
   - Import the already-exported `AN_NOTES` and `AN_NO_FALLBACK` constants from `snek_ledger::command` in [`rattle/snek_plan/src/steps.rt`](/rattle/snek_plan/src/steps.rt) and [`rattle/snek_plan/specs/Steps.antt`](/rattle/snek_plan/specs/Steps.antt).
   - Extend `Making::Fast` (e.g., `Making::Fast { notes: bool, no_fallback: bool }` or the four explicit combinations matching `Plan::o3_flags`'s canonical order `-O3 --whole-program [--notes] [--no-fallback]`) in [`rattle/snek_plan/src/steps.rt:27-34,406-420`](/rattle/snek_plan/src/steps.rt#L27-L34), [`rattle/snek_plan/specs/Steps.antt:255-263`](/rattle/snek_plan/specs/Steps.antt#L255-L263), and [`rattle/snek_plan/lemmas/Reading.antt:180-193`](/rattle/snek_plan/lemmas/Reading.antt#L180-L193) (`verdict_only`).
   - Update `is_program` in [`rattle/snek_plan/src/covers.rt:160-199`](/rattle/snek_plan/src/covers.rt#L160-L199) to accept exactly `Making::Executable` and the four canonical `Making::Fast` combinations on the optional fifth executable step — continuing to reject unknown flags, reordered flags, or diagnostic flags on `Making::Mir` / `Making::Executable`. (`Plans.antt:83-95` and `Checks.antt:38-55` do not reference `Executable` or `Fast`, keeping the proof delta minimal.)

2. **Update recorded cases and re-prove the runner chain:**
   - Extend [`rattle/snek_plan/cases.py:109-111`](/rattle/snek_plan/cases.py#L109-L111) and regenerate `rattle/snek_plan/cases.txt` so recorded interpreter cases exercise `--notes`, `--no-fallback`, and both together.
   - Run `just mir --upload snek_plan` and `just prove snek_standing snek_runner`. Because [`snek/build.rs:44`](/snek/build.rs#L44) and [`snek/src/bundle.rs:68-73`](/snek/src/bundle.rs#L68-L73) embed `rattle/snek_plan` into `bundle::bootstrap_key()`, the runner binary rebuilds automatically with no ARM64 stdlib bundle change required.

3. **Add gated runner regression tests ([`snek/src/runner/test.rs`](/snek/src/runner/test.rs)):**
   - Add positive native-runner tests verifying `--o3 --notes`, `--o3 --no-fallback`, and `--o3 --notes --no-fallback` settle as proven.
   - Add negative native-runner tests verifying an unknown flag (`--o3 --unknown`), reordered flags (`--no-fallback --notes`), and `--notes` on a non-`-O3` executable step are still rejected (`Verdict::Wrong`).
   - These run automatically in the `[tests.prove]` gate via [`rattle/test_runner.sh`](/rattle/test_runner.sh) ([`quest.toml:179-234`](/quest.toml#L179-L234)).

4. **Verification (proven vs tested):**
   - **Proven:** 64-bit MIR proofs of `snek_plan` (`nothing_is_stale`, `nothing_else_is_read`, `IsProgram`), `snek_standing`, and `snek_runner` (conditional on [`rattle/snek_runner/snek_runner.verdict.axioms`](/rattle/snek_runner/snek_runner.verdict.axioms)).
   - **Tested only:** Interpreter case replay (`cases.txt`), `snek/src/runner/test.rs`, `just test-runner` (which runs `rattle/test_runner.sh`, `rattle/test.sh` including `"first notes run"`, and `rattle/test_external.sh`), and `just ci`.

## Closes

- [prove --o3 --notes is refused by the native runner: the plan check knows no diagnostic flags](https://github.com/kixel-ai/snek/issues/721)

## Related

- [Unify snek_runner across all proving hosts and retire duplicate Rust planning](/quest/m12/unify-snek-runner-and-retire-rust-decider.md) - broader runner consolidation tracked independently

## Hosts

- linux - proves `snek_plan`, `snek_standing`, and `snek_runner` and runs native runner tests
- x86_64 - native x86-64 `-O3` backend and `snek_runner` proving host
