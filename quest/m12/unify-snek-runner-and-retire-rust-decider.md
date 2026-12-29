# [M] Unify snek_runner across all proving hosts and retire the duplicate Rust decider

## Goal

End the dual-planner tax between Rust ([`snek/src/plan.rs`](/snek/src/plan.rs), `session.rs`, `ledger.rs` — 4,426 LOC) and proven Rattle ([`rattle/snek_runner`](/rattle/snek_runner) + its 6 kernel crates): extend `snek_runner`'s graph protocol to cover the full mixed library/program/linked-image/trial/status surface (resolving the exact gaps that forced PR `#650`'s partial-subset No-Go in [`quest/m12/README.md`](/quest/m12/README.md)), make proven `snek_runner` the default decider on **all three proving hosts** (`x86_64-linux`, `aarch64-linux`, and `aarch64-darwin`), and delete the duplicate Rust planner/ledger/standing decider (retaining only a minimal explicit bootstrap path for proving edits to the 6 runner crates themselves).

Non-goals: rewriting CLI parsing, TOML manifest loading, HTTP/R2 transfer, or cache storage in Rattle, changing Rattle's MIR proof semantics, or removing the explicit `--unsafe-rust-runner` bootstrap escape hatch when editing `snek_key`..`snek_runner`.

## Plan

Decided 2026-12-29 (maintainer, `/quest-plan` vision/agents audit):
- ✅ Invest in the full mixed-graph `snek_runner` protocol across `x86_64-linux`, `aarch64-linux`, and `aarch64-darwin` so the proven Rattle kernel becomes the single authoritative decider everywhere and the duplicate 4.4k-LOC Rust decider can be deleted — superseding PR `#650`'s No-Go (which tested only a narrow single-program library subset and therefore retired zero Rust lines) (rejected: maintaining two full planners forever; keeping ARM64 Linux and macOS on the unproved Rust decider indefinitely).

Verified baseline on `main`:
- [`quest/m12/README.md`](/quest/m12/README.md) documents the exact blockers from PR `#650`: the prototype could not express mixed library/program batches, linked `[foreign]` images, or all `status` targets, did not preserve saved answers / trial history / exports / `explain` diagnostics, and [`snek/src/runner/setup.rs`](/snek/src/runner/setup.rs) rejects ARM64 Mach-O runners on macOS (expecting an ELF machine ID).
- On ARM64 Linux and ARM64 macOS, the Rust bootstrap still decides by default (`quest/m19/adopt-wave1-fork-stdlib.md` promotes ARM64 Linux hosted `snek_runner`).

Implementation steps:

1. **Extend `rattle/snek_runner` protocol for full mixed-graph requests ([`rattle/snek_runner/src/`](/rattle/snek_runner/src), [`rattle/snek_plan/`](/rattle/snek_plan), [`rattle/snek_standing/`](/rattle/snek_standing)):**
   - Represent full crate DAG requests cleanly: mixed libraries + programs + `--tests` + `--only` trials + `[foreign]` linked images + all `status` targets (`mir`, `linux`, `hosted`, `tests`, `trial`).
   - Build the canonical step graph, deduplicated shared steps, weights, and claims directly inside proven Rattle (`snek_plan` + `snek_runner`), preserving saved `status` answers, trial history, export lists, and per-step `explain` diagnostics without losing the 482 ms warm-status fast path.
   - Keep `nothing_is_stale`, `nothing_else_is_read`, and `Covers` proofs intact and conditional only on `snek_runner`'s audited C axioms ([`rattle/snek_runner/snek_runner.verdict.axioms`](/rattle/snek_runner/snek_runner.verdict.axioms)).
2. **Promote `snek_runner` to default across all three proving hosts ([`snek/src/runner/setup.rs`](/snek/src/runner/setup.rs), [`snek/src/runner.rs`](/snek/src/runner.rs)):**
   - Accept validated ARM64 Mach-O binaries alongside ELF (`x86_64` / `aarch64`) in `snek/src/runner/setup.rs` so Apple Silicon builds and runs `snek_runner` via `mir2llvm` (with Darwin-appropriate foreign-image handling matching ARM64 Linux's explicit `foreign_image_unchecked` reporting).
   - Enable `snek_runner` as the default decider on `x86_64-linux`, `aarch64-linux`, and `aarch64-darwin`.
3. **Delete the duplicate Rust decider:**
   - Once all three proving hosts pass parity against the full test suite (`rattle/test_runner.sh`, `snek/src/runner/test.rs`, `snek/tests/standalone.sh`), retire the duplicate Rust plan-replay / `agree` / standing-settlement logic from `snek/src/plan.rs`, `session.rs`, `ledger.rs`, and `runner.rs`, keeping only the minimal bootstrapper needed to prove `snek_runner` itself when its 6 crates change.
4. **Verification (proven vs tested):**
   - **Proven:** `snek_key`, `snek_ledger`, `snek_plan`, `snek_schedule`, `snek_builds`, `snek_standing`, and `snek_runner` 64-bit MIR proofs (conditional on `snek_runner.verdict.axioms`).
   - **Tested only:** Runner IPC, Mach-O/ELF binary validation, tampered-input rejection tests across all three hosts (`x86_64-linux`, `aarch64-linux`, `aarch64-darwin`), `scale.py` 500-crate status latency (must not regress past warm-status baseline), and `just ci`.

## Related

- [Close snek_runner trust-boundary, extern-skip, and stdlib-integrity bypasses](/quest/m12/harden-snek-runner-trust-boundary.md) - closes `Covers` / `stdlib.manifest.sha256` / `--runner` gaps first (PR `#706`)
- [Complete SHA-256 backend acceleration after fork pin](/quest/m19/adopt-wave1-fork-stdlib.md) - promotes SHA2-accelerated hosted `snek_runner` on ARM64 Linux
- [Check byte-identical self-hosting on ARM64 macOS](/quest/m19/macos-arm64-proving.md) - Darwin compiler/hosted parity context

## Hosts

- linux - proves `snek_runner` and runs x86-64 + ARM64 runner gates
- macos - verifies Mach-O `snek_runner` build, parity, and tampered-plan rejection on Apple Silicon
- x86_64
- aarch64
