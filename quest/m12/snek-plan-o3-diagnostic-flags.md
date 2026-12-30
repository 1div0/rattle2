# [S] Accept -O3 diagnostic flags in proven snek_plan and snek_builds

## Goal

Extend proven [`rattle/snek_plan`](/rattle/snek_plan), [`rattle/snek_builds`](/rattle/snek_builds), and [`rattle/snek_standing`](/rattle/snek_standing) so `snek_runner` accepts `--notes` and/or `--no-fallback` (in the canonical order emitted by `Plan::o3_flags` and `Plan::join`) on both plain `-O3 --whole-program` verdicts and `[foreign]` linked verdicts while continuing to reject unknown, reordered, or non-`-O3` diagnostic flags, and gate runner + recorded-plan regression tests.

Non-goals: loosening `snek_plan` or `snek_builds` with a blanket "ignore extra flags" rule, compiling `-O3` programs twice in a separate unclaimed diagnostic step, changing the `snek_standing` wire format (`replay.rt`), or refactoring `snek_runner`'s protocol (tracked in [`unify-snek-runner-and-retire-rust-decider.md`](/quest/m12/unify-snek-runner-and-retire-rust-decider.md)).

## Plan

Decided 2026-12-29 (`/quest-import` triage for [`#721`](https://github.com/kixel-ai/snek/issues/721)):
- ✅ Extend proven `rattle/snek_plan`'s `Making::Fast` and `rattle/snek_builds`'s `foreign::join` / `snek_standing::assumes::is_joined` to explicitly accept the already-whitelisted `--notes` and `--no-fallback` flags in canonical order, and add gated regression tests in `snek/src/runner/test.rs` plus recorded plan cases (rejected: running diagnostic flags outside the proven claim, which compiles twice or downgrades `--no-fallback`; folding a broken CLI flag into the `[M]` `unify-snek-runner-and-retire-rust-decider.md` refactor).

Verified baseline on `main`:
- Commit `06882a8e8` added `--notes` and `--no-fallback` to `Plan::o3_flags` / `o3_diagnostics` ([`snek/src/plan.rs:719-734`](/snek/src/plan.rs#L719-L734), [`1685-1693`](/snek/src/plan.rs#L1685-L1693)) and `Plan::join` ([`snek/src/plan.rs:1234-1237`](/snek/src/plan.rs#L1234-L1237), inserting `o3_diagnostics()` between `--foreign-stack <stack>` and `--axiom ...`), Rust's ledger allowlist ([`snek/src/ledger.rs:467-468`](/snek/src/ledger.rs#L467-L468)), Rattle's `snek_ledger` ([`rattle/snek_ledger/src/command.rt:36-37,113-114`](/rattle/snek_ledger/src/command.rt#L36-L37), [`rattle/snek_ledger/specs/Commands.antt:15,37`](/rattle/snek_ledger/specs/Commands.antt#L15)), and [`rattle/test.sh:266-282`](/rattle/test.sh#L266-L282) (`"first notes run"`), but did not update `rattle/snek_plan` or `rattle/snek_builds`/`rattle/snek_standing`.
- For plain programs, [`rattle/snek_plan/src/steps.rt:27-34,406-420`](/rattle/snek_plan/src/steps.rt#L27-L34) and [`rattle/snek_plan/specs/Steps.antt:255-263`](/rattle/snek_plan/specs/Steps.antt#L255-L263) emit only `-O3 --whole-program` for `Making::Fast`, and [`rattle/snek_plan/src/covers.rt:160-199`](/rattle/snek_plan/src/covers.rt#L160-L199) (`is_program`) accepts only `left == 4`, `Making::Executable`, or `Making::Fast`.
- For `[foreign]` programs (`Mode::Linked` and `Mode::Joined`), [`rattle/snek_builds/src/foreign.rt:193-207`](/rattle/snek_builds/src/foreign.rt#L193-L207) (`join`), [`rattle/snek_builds/specs/Foreign.antt:94-103`](/rattle/snek_builds/specs/Foreign.antt#L94-L103) (`opens_join`), and [`rattle/snek_standing/src/assumes.rt:66-123`](/rattle/snek_standing/src/assumes.rt#L66-L123) (`is_added`, `is_whole`, `is_joined`) expect `-O3 --image ... --foreign-stack ... --axiom ...` with no diagnostic flags, causing `Verdict::Wrong` at [`snek/src/runner.rs:507-513`](/snek/src/runner.rs#L507-L513) for `snek prove --o3 --notes` on both plain and `[foreign]` programs.

Implementation steps:

1. **Extend `Making::Fast` in [`rattle/snek_plan`](/rattle/snek_plan):**
   - Import the already-exported `AN_NOTES` and `AN_NO_FALLBACK` constants from `snek_ledger::command` in [`rattle/snek_plan/src/steps.rt`](/rattle/snek_plan/src/steps.rt) and [`rattle/snek_plan/specs/Steps.antt`](/rattle/snek_plan/specs/Steps.antt).
   - Extend `Making::Fast` (e.g., `Making::Fast { notes: bool, no_fallback: bool }` or the four explicit combinations matching `Plan::o3_flags`'s canonical order `-O3 --whole-program [--notes] [--no-fallback]`) in [`rattle/snek_plan/src/steps.rt:27-34,406-420`](/rattle/snek_plan/src/steps.rt#L27-L34), [`rattle/snek_plan/specs/Steps.antt:255-263`](/rattle/snek_plan/specs/Steps.antt#L255-L263), and [`rattle/snek_plan/lemmas/Reading.antt:180-193`](/rattle/snek_plan/lemmas/Reading.antt#L180-L193) (`verdict_only`).
   - Update `is_program` in [`rattle/snek_plan/src/covers.rt:160-199`](/rattle/snek_plan/src/covers.rt#L160-L199) to accept exactly `Making::Executable` and the four canonical `Making::Fast` combinations on the optional fifth executable step — continuing to reject unknown flags, reordered flags, or diagnostic flags on `Making::Mir` / `Making::Executable`. (`Plans.antt:83-95` and `Checks.antt:38-55` do not reference `Executable` or `Fast`, keeping the proof delta minimal.)

2. **Extend `[foreign]` `join` in [`rattle/snek_builds`](/rattle/snek_builds) and [`rattle/snek_standing`](/rattle/snek_standing):**
   - Pass the same 4-way diagnostic combination (`notes: bool, no_fallback: bool`, without modifying the wire-decoded `Joining` struct in `rattle/snek_standing/src/replay.rt:198`) to `join` / `opens_join` in [`rattle/snek_builds/src/foreign.rt:193-207`](/rattle/snek_builds/src/foreign.rt#L193-L207) and [`rattle/snek_builds/specs/Foreign.antt:94-103`](/rattle/snek_builds/specs/Foreign.antt#L94-L103), emitting `AN_NOTES` and/or `AN_NO_FALLBACK` right between `--foreign-stack` and `--axiom` (matching `Plan::join` at [`snek/src/plan.rs:1234-1237`](/snek/src/plan.rs#L1234-L1237)).
   - Update `is_joined` in [`rattle/snek_standing/src/assumes.rt:101-123`](/rattle/snek_standing/src/assumes.rt#L101-L123), `IsJoined` in [`rattle/snek_standing/specs/Given.antt:18-26`](/rattle/snek_standing/specs/Given.antt#L18-L26), and [`rattle/snek_standing/lemmas/Current.antt`](/rattle/snek_standing/lemmas/Current.antt) so both `Role::Linked` (`is_whole`) and `Role::Joined` (`is_added`) accept the exact four canonical diagnostic combinations while keeping all axiom/image/input proofs unchanged.

3. **Update recorded cases and re-prove the runner chain:**
   - Extend [`rattle/snek_plan/cases.py:109-111`](/rattle/snek_plan/cases.py#L109-L111) and [`rattle/snek_standing/cases.py`](/rattle/snek_standing/cases.py) (and regenerate [`rattle/snek_plan/mir/cases.txt`](/rattle/snek_plan/mir/cases.txt) and [`rattle/snek_standing/mir/cases.txt`](/rattle/snek_standing/mir/cases.txt)) so recorded interpreter cases exercise `--notes`, `--no-fallback`, both together, and negative passed-step plans (e.g., unknown/reordered flags on `State::Done` steps) that `is_program` / `is_joined` must refuse.
   - Run `just mir --upload snek_plan snek_builds snek_standing` and `just prove snek_runner`. Because [`snek/build.rs:44-47`](/snek/build.rs#L44-L47) and [`snek/src/bundle.rs:68-73`](/snek/src/bundle.rs#L68-L73) embed `rattle/snek_*` into `bundle::bootstrap_key()`, the runner binary rebuilds automatically with no ARM64 stdlib bundle change required.

4. **Add gated runner regression tests ([`snek/src/runner/test.rs`](/snek/src/runner/test.rs)):**
   - Add positive native-runner tests verifying `--o3 --notes`, `--o3 --no-fallback`, and `--o3 --notes --no-fallback` settle as proven for plain programs and conditional-proven for `[foreign]` programs.
   - Add negative native-runner tests verifying:
     - a flag that Rattle itself rejects (`--o3 --unknown`) reports `Verdict::Failed` (because [`rattle/snek_ledger/src/settle.rt:66-86`](/rattle/snek_ledger/src/settle.rt#L66-L86) and [`rattle/snek_standing/src/standing.rt:71-73`](/rattle/snek_standing/src/standing.rt#L71-L73) report `Failed` before plan comparison when a step fails), and
     - a command that Rattle accepts in a disallowed order or mode (e.g., reordered `--no-fallback --notes`, or `--notes` on a non-`-O3` executable, in addition to the passed-step `cases.py` negative plans) is rejected by `is_program` / `is_joined` as `Verdict::Wrong`.
   - These run automatically in the `[tests.prove]` gate via [`rattle/test_runner.sh`](/rattle/test_runner.sh) ([`quest.toml:179-234`](/quest.toml#L179-L234)).

5. **Verification (proven vs tested):**
   - **Proven:** 64-bit MIR proofs of `snek_plan` (`nothing_is_stale`, `nothing_else_is_read`, `IsProgram`), `snek_builds`, `snek_standing` (`IsJoined`, `the_list_is_its`), and `snek_runner` (conditional on [`rattle/snek_runner/snek_runner.verdict.axioms`](/rattle/snek_runner/snek_runner.verdict.axioms)).
   - **Tested only:** Interpreter case replay (`rattle/snek_plan/mir/cases.txt`, `rattle/snek_standing/mir/cases.txt`), `snek/src/runner/test.rs`, `just test-runner` (which runs `rattle/test_runner.sh`, `rattle/test.sh` including `"first notes run"`, and `rattle/test_external.sh`), and `just ci`.

## Closes

- [prove --o3 --notes is refused by the native runner: the plan check knows no diagnostic flags](https://github.com/kixel-ai/snek/issues/721)

## Related

- [Unify snek_runner across all proving hosts and retire duplicate Rust planning](/quest/m12/unify-snek-runner-and-retire-rust-decider.md) - broader runner consolidation tracked independently

## Hosts

- linux - proves `snek_plan`, `snek_builds`, `snek_standing`, and `snek_runner` and runs native runner tests
- x86_64 - native x86-64 `-O3` backend and `snek_runner` proving host
