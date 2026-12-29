# [M] Spike declarative crate-graph handoff making snek_runner the single proof planner

## Goal

Run a time-boxed spike inverting the Rust↔`snek_runner` split so Rust [`snek`](/snek) sends a declarative crate graph (crates, dependencies, pinned toolchain hashes, requested mode) to proven [`rattle/snek_runner`](/rattle/snek_runner) + [`rattle/snek_plan`](/rattle/snek_plan) — letting the proven Rattle kernel generate and execute the proof/check/status step graph directly instead of building a 2,257-line duplicate step graph in [`snek/src/plan.rs`](/snek/src/plan.rs) and replaying `Verdicts::agree` in [`snek/src/runner.rs`](/snek/src/runner.rs) — and verify ARM64/macOS `mir2llvm` runner compatibility before committing to deleting the duplicate Rust step builder.

Non-goals: deleting the Rust bootstrap (`SNEK_RUNNER=rust`) needed to prove `snek_runner` itself when editing the 6 kernel crates, rewriting `snek.toml` manifest parsing in Rattle, removing `snek test` (`snek/src/tester/`), or weakening any theorem in `snek_plan`/`snek_standing`/`snek_ledger`.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Spike declarative crate-graph handoff to `snek_runner` so the proven Rattle kernel becomes the single authoritative proof/check/status step planner and executor, measuring LOC reduction and ARM64/macOS `mir2llvm` runner parity before committing to full deletion of duplicate Rust planning/replay paths (rejected: continuing to duplicate every new mode across both `snek/src/plan.rs` and `rattle/snek_plan` + `snek/src/runner.rs`).

Spike plan (time-boxed):

1. **Audit what `snek_plan` already constructs vs what `snek/src/plan.rs` duplicates:**
   - Per [`rattle/snek_plan/README.md`](/rattle/snek_plan/README.md), `snek_plan` already derives the full set of proof steps from the crates of a claim and checks exact equality against the untrusted plan sent by Rust; [`snek/src/runner.rs`](/snek/src/runner.rs) (1,111 lines) serializes the entire Rust-built plan over an 8-tag pipe and then replays every step into `snek::session::Session` to check `Verdicts::agree`.
   - Prototype a declarative request path (crate list + deps + `of_program`/`foreign` metadata + mode `Prove`/`Check`/`Status`) where `snek_plan`/`snek_runner` emits and runs its own steps directly and returns verdicts + `explain` records, eliminating the Rust-side step synthesis and full `Session` replay for runner-handled modes.

2. **Check ARM64 Linux and macOS (`mir2llvm`) runner parity:**
   - Verify whether `mir2llvm`-built `snek_runner` (already tested on ARM64 Linux in `quest.toml:174-184` and extended to macOS in [`macos-arm64-proving.md`](/quest/m19/macos-arm64-proving.md)) can handle all modes cleanly under the declarative protocol, documenting the exact remaining gaps for `[foreign]` crates on non-x86-64 hosts.

3. **Security/tamper checks and go/no-go decision record:**
   - Run [`rattle/test_runner.sh`](/rattle/test_runner.sh) and the tampered-input tests in [`snek/src/runner/test.rs`](/snek/src/runner/test.rs) against the declarative protocol to confirm every soundness property holds (edited/missing file, swapped hash, hidden `extern`, trial passed off as proof, undeclared foreign image script).
   - Measure: (a) how many lines of [`snek/src/plan.rs`](/snek/src/plan.rs), [`snek/src/runner.rs`](/snek/src/runner.rs), [`snek/src/session.rs`](/snek/src/session.rs), and [`snek/src/ledger.rs`](/snek/src/ledger.rs) can be deleted while keeping a minimal bootstrap path for editing `snek_runner` itself, (b) `snek status` latency at 500 crates (`just snek-bench`), and (c) proof-time impact on `snek_plan` / `snek_runner`.
   - Record a clear **Go/No-Go** recommendation in [`quest/m12/README.md`](/quest/m12/README.md) (or a follow-up cutover quest if Go).

4. **Proven vs tested:** Any new/modified code in `rattle/snek_plan` and `rattle/snek_runner` must retain its Rattle MIR proofs (`nothing_is_stale`, `nothing_else_is_read`, UB-freedom conditional on `snek_runner.verdict.axioms`); Rust IPC, CLI UX, and `mir2llvm`-built runners on ARM64/macOS remain **tested only**.

## Related

- [Enable native aarch64-darwin proving on macOS via mir2llvm](/quest/m19/macos-arm64-proving.md) - extends `mir2llvm`-compiled `snek_runner` to macOS

## Hosts

- linux - proves `snek_plan`/`snek_runner` and runs `rattle/test_runner.sh`
- x86_64
- aarch64
