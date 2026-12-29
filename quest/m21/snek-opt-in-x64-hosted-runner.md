# [M] Add explicit opt-in x86-64 snek hosted-LLVM runner

## Goal

Enable an explicit opt-in **tested-only** `mir2llvm` hosted execution path on `x86_64-linux` in [`snek`](/snek) (`snek/src/hosted_llvm.rs`, `main.rs`, `plan.rs`, `repo.rs`, `drive.rs`) via **both** a `--hosted` CLI flag on executable-building/running commands and an optional per-crate `hosted = true` setting in crate `snek.toml`, while keeping Rattle's verified native x86-64 backend strictly as the default with zero silent fallback.

Non-goals: silently falling back to `mir2llvm` on `x86_64-linux` when Rattle's native linker refuses an unmodeled syscall, bypassing x86-64 `[foreign]` verdict/axiom checks, adding Linux `io_uring` syscalls to `mir2llvm` (tracked separately in [`/quest/m21/hosted-linux-io-uring.md`](/quest/m21/hosted-linux-io-uring.md)), changing ARM64 Linux or macOS automatic hosted defaults, or claiming Rattle's MIR proofs cover `mir2llvm` lowering or `hosted.c`.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Split the opt-in `x86_64-linux` hosted-LLVM runner out of the former `[L]` `hosted-linux-io-uring-and-x64-runner.md` so it unblocks immediately as a standalone `[M]` quest ahead of `kixel-ai/rattle#57` (shrinking `hosted-linux-io-uring.md` to `[M]`) (rejected: keeping the x86-64 hosted runner blocked on 0-file draft PR `kixel-ai/rattle#57`).
- ✅ Expose **both** an explicit `--hosted` CLI flag on executable-building/running commands (for ad-hoc opt-in on `snek prove`/`run`/`bench`) AND an optional per-crate `hosted = true` in crate `snek.toml` (so binaries targeting unmodeled syscalls like `io_uring` build cleanly in `just ci` without `Plan::verdicts` trying to native-link them), keeping verified native x86-64 default with zero silent fallback (rejected: `--hosted` CLI flag only; per-crate `snek.toml` opt-in only; silent fallback).

Verified baseline on `main`:
- [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L64-L72) already accepts `Target::LinuxX64`, `Target::LinuxArm64`, and `Target::MacArm64`.
- [`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L195-L208) currently rejects `Target::LinuxX64` in `host_target()` (`matches!(target, Target::LinuxArm64 | Target::MacArm64)`) and wires `use_hosted()` to `!crate::is_native()`.
- [`snek/src/main.rs`](/snek/src/main.rs#L507-L572) instantiates `hosted: Option<hosted_llvm::Builder>` only when `use_hosted()` is true; [`snek/src/repo.rs`](/snek/src/repo.rs#L985) populates `hosted_tooling` only when `!crate::is_native()`; [`snek/src/main.rs`](/snek/src/main.rs#L616) and [`snek/src/main.rs`](/snek/src/main.rs#L723-L724) switch `[foreign]` proving and `snek status` targets host-wide on `uses_hosted()`, while [`snek/src/plan.rs`](/snek/src/plan.rs#L33) (`HOSTED_BUILD`), `Plan::for_hosted`, and [`snek/src/drive.rs`](/snek/src/drive.rs#L344) (`"tested (mir2llvm)"`, `check_proven`) already keep native Linux and hosted-LLVM builds distinct.

Implementation steps:

1. **Permit explicit `Target::LinuxX64` opt-in in [`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs):**
   - Extend `host_target()` (or add an explicit opt-in helper) to permit `Target::LinuxX64` when requested via `--hosted` or per-crate `hosted = true`, while keeping `use_hosted()` returning `false` by default on `x86_64-linux` so verified native x86-64 remains the default for all non-opted-in crates and commands.
   - Never silently fall back to `mir2llvm` when Rattle's native x86-64 linker refuses an unmodeled syscall.

2. **Wire `--hosted` CLI flag and per-crate `hosted = true` in `snek.toml` ([`snek/src/main.rs`](/snek/src/main.rs), `snek/src/manifest.rs`, [`snek/src/plan.rs`](/snek/src/plan.rs), [`snek/src/repo.rs`](/snek/src/repo.rs), [`snek/src/drive.rs`](/snek/src/drive.rs)):**
   - Parse optional `hosted = true` (default `false`) in crate `snek.toml` (refusing invalid combinations cleanly, e.g., documenting/enforcing how it interacts with `[foreign]`) and add `--hosted` to executable-building/running CLI commands (`prove`, `bench`, etc.) instead of flipping host-wide `use_hosted()`.
   - On `x86_64-linux`, wire `repo.rs` / `plan.rs` (`join_tool`) so opted-in hosted builds reuse the native x86-64 `join`/`mirtext` tools rather than requiring ARM64-bundle `helpers.sha256` entries, and ensure `Plan::verdicts` skips native x86-64 linking for crates marked `hosted = true` while still proving their 64-bit MIR.
   - Preserve native `[foreign]` verdict + axiom checking on `x86_64-linux` ([`snek/src/main.rs`](/snek/src/main.rs#L616)) — the opt-in affects executable lowering only, never bypassing x86-64 axiom checks.
   - Keep `snek status` on `x86_64-linux` able to display both native `Target::Linux` and opted-in `Target::Hosted` records, keep `hosted_llvm::check_proven` enforced on proven hosted builds, and label opted-in executable output explicitly as **tested only (`mir2llvm`)**.

3. **Verification (proven vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs for all proved crates are unchanged; opting into `mir2llvm` hosted execution does not extend Rattle's MIR proof to LLVM lowering or `hosted.c`.
   - **Tested only:**
     - Update unit tests in [`snek/src/hosted_llvm/test.rs`](/snek/src/hosted_llvm/test.rs#L24) (`hosted_selection_keeps_x86_native_default`) and add tests covering explicit `--hosted` CLI opt-in, per-crate `hosted = true` parsing and planning, default native x86-64 preservation (no silent fallback), `[foreign]` axiom-check preservation, and `Target::Hosted` standing visibility in `snek status`.
     - Build and run an opted-in hosted Rattle executable end-to-end on real `x86_64-linux` (verifying `tested (mir2llvm)` reporting) and document the `--hosted` / `hosted = true` opt-in and trust boundary in [`docs/proving.md`](/docs/proving.md) and [`mir2llvm/tests/hosted/README.md`](/mir2llvm/tests/hosted/README.md).
     - Run `just ci` on `x86_64-linux` (and confirm ARM64 Linux / macOS non-regression).

## Related

- [Add Linux io_uring shims to mir2llvm hosted runtime](/quest/m21/hosted-linux-io-uring.md) - downstream consumer running hosted `io_uring` binaries on `x86_64-linux`
- [Complete SHA-256 backend acceleration after fork pin](/quest/m19/adopt-wave1-fork-stdlib.md) - sibling quest evaluating a hardware-enabled `mir2llvm` runner option on `x86_64`
- [mir2llvm: hosted Linux runtime support for io_uring, SCM_RIGHTS, and std::process::Command](https://github.com/kixel-ai/rattle2/issues/597) - parent tracking issue

## Hosts

- linux
- x86_64 - verifies explicit opt-in `snek` hosted-LLVM execution, native default preservation, and `[foreign]` axiom checks on `x86_64-linux`
