# [S] Restore fast stamp-cached stdlib verification on snek check and warm prove no-ops

## Goal

Eliminate PR [#706](https://github.com/kixel-ai/snek/pull/706)'s unconditional 3 GB unpacked-stdlib SHA-256 re-hash (~17 CPU-seconds / 3.8–8.5 s wall per invocation) on inner-loop `snek check` (which explicitly proves nothing) and on warm 0-step `snek prove` no-ops, while preserving fail-closed byte verification whenever proof steps execute, verdicts are written/uploaded, or `snek toolchain` / `snek cache verify` runs.

Non-goals: weakening `snek_runner`'s trust boundary for written/uploaded `proven` verdicts, removing `[rattle.hosts].manifest`, or skipping full byte verification in `snek toolchain` and `snek cache verify`.

## Plan

Decided 2026-12-30 (maintainer, `/quest-plan` 24h PR audit):
- ✅ Restore stamp-cached `Seen` stdlib checks on `snek check` and avoid full 3 GB stdlib re-hashing on warm 0-step `snek prove` no-ops, while keeping full byte verification whenever proof steps actually execute, `--no-cache` / `--write` / `--upload` runs, or `snek toolchain` / `snek cache verify` checks the bundle (rejected: keeping unconditional 3 GB stdlib hashing on every `snek check` and warm `prove` invocation).

Verified baseline on `main`:
- [`snek/src/cmd/check.rs:11`](/snek/src/cmd/check.rs#L11) opens `Host::with(..., Policy::Reuse, ...)` and [`snek/src/main.rs:605-611`](/snek/src/main.rs#L605-L611) only passes `Some(&seen)` to `toolchain::verify_files` under `Policy::OnlyLook` (`snek status`).
- [`rattle/snek_runner/src/main.rt:71-73`](/rattle/snek_runner/src/main.rt#L71-L73) unconditionally runs `library::verify(&host.stdlib, host.manifest)` (spawning 16 threads to hash all 3 GB of the unpacked stdlib in 16 MiB pieces) whenever `!only_look` — even on `snek check` trials and on warm `snek prove` calls where every step hits the cache and zero steps execute.

Implementation steps:

1. **Fast stamp-cached stdlib & compiler check for `snek check` (`Mode::Trial`):**
   - Because `snek check` is explicitly trial-only (proves nothing, cannot `--write` or `--upload`), pass stamp-based verification (`Some(&seen)` in Rust and the corresponding stamp-checked mode in `snek_runner` / `Host::with`) so inner-loop `snek check CRATE --only FN` avoids hashing 3 GB of stdlib files on every edit-trial cycle while still refusing any file whose size/mtime stamp changed and fails byte check.
2. **Avoid unconditional 3 GB re-hashing on warm 0-step `snek prove` no-ops:**
   - Check unpacked stdlib file stamps via `Seen` up front (matching `snek status`), and trigger full byte verification (`library::verify` in `snek_runner` / `verify_files(..., None)` in Rust) **before** executing any step, whenever `--no-cache`, `--write`, or `--upload` is set, or whenever any stdlib file stamp differs from `Seen`.
   - Ensure a warm `snek prove` with zero steps to execute (and unchanged stdlib stamps) completes in sub-second wall time while any modified stdlib file (even with a preserved or altered stamp on `--write`/`--upload`/execution, or altered stamp on read-only warm check) still fails closed.
   - Keep `snek toolchain` and `snek cache verify` hashing every byte unconditionally.
3. **Verification & measurements (proven vs tested):**
   - **Proven:** re-prove [`rattle/snek_runner`](/rattle/snek_runner) (conditional on its 6 foreign axioms) if its wire/startup check changes, and upload updated MIR via `just mir --upload snek_runner`.
   - **Tested only:** add unit/integration tests confirming (a) a modified stdlib file still fails `snek check`, `snek prove`, `snek prove --write`, and `snek cache verify`, (b) `snek check` and warm 0-step `snek prove` do not re-hash all 3 GB when `Seen` matches, and (c) record 5 alternating before/after wall & CPU measurements on `snek check` and warm `snek prove` on Linux (`x86_64` and `aarch64`). Run `just ci`.

## Related

- [Close runner trust-boundary, extern-skip, and stdlib bypasses](https://github.com/kixel-ai/snek/pull/706) - introduced the unconditional 3 GB stdlib re-hash on `Policy::Reuse`
- [Unify snek_runner across all proving hosts and retire duplicate Rust planning](/quest/m12/unify-snek-runner-and-retire-rust-decider.md) - sibling runner architecture quest

## Hosts

- linux - proves `snek_runner` and measures wall/CPU savings on x86-64 and ARM64
- x86_64
- aarch64
