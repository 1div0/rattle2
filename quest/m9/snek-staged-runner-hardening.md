# [M] Harden snek staged runner, snek_runner trust boundary, process teardown, and release gates

## Goal

Fix the P0/P1 regressions introduced in [`#525`](https://github.com/kixel-ai/rattle2/pull/525), [`#470`](https://github.com/kixel-ai/rattle2/pull/470), [`#504`](https://github.com/kixel-ai/rattle2/pull/504), and [`#332`](https://github.com/kixel-ai/rattle2/pull/332) before cutting `snek-v0.2.0` (fixing regressions shipped in [`snek-v0.1.1`](https://github.com/kixel-ai/rattle2/releases/tag/snek-v0.1.1)): restore `snek_runner`'s Rattle-vs-Rust proof trust boundary and `--untracked` incremental caching, replace the racy/broken `sandbox/process.rs` teardown across Linux/macOS/Windows, close the `sweep_stale` race and `checked/` prune-invalidation hole, remove hardcoded `native_ffi` and release-binary `__scale`, fix `#525`'s Windows regressions and bit-rotted `snek_builds/src/{programs,runs}.rt`, restore `#472`'s `interpret` tests, and stop `.github/workflows/release.yml` from accidentally proving from scratch on 16 GB `ubuntu-24.04` runners.

Non-goals: re-introducing `bwrap` or Nix `rattle-root` for trusted proof steps, changing `snek/src/store.rs` lease locking (owned by [`/quest/m9/snek-windows-store.md`](/quest/m9/snek-windows-store.md)), or adding native macOS/Windows Rattle proving.

## Plan

Decided 2026-12-27 (maintainer, `/quest-plan`):
- ✅ Restore `snek_runner`'s independent authority over proof steps (stage proof steps and exec `stdlib/rattle` directly in `snek_runner`, hash `worker` in Rattle for non-proof steps rather than accepting unverified `host.code` over stdin) and restore `--untracked` so leaf-crate edits stop invalidating entire upstream DAGs (rejected: keeping Rust `worker __step` inside the proof TCB with only a worker hash; deleting the `snek_runner` vs Rust TCB split altogether).

1. **Restore `snek_runner`'s trust boundary & update bit-rotted `snek_builds`**
   - [`rattle/snek_runner/src/seal.rt`](/rattle/snek_runner/src/seal.rt#L1-L67) currently reads `code` and `worker` verbatim from Rust `snek` over stdin with zero hashing (leaving `use crate::disk::hash;` unused at line 2) and delegates every proof step (`contracts`, `theorem`, `typing`, `verdict`, `build`, `axioms`) to unverified Rust `worker __step` ([`drive.rt:275-303`](/rattle/snek_runner/src/drive.rt#L275-L303), [`job.rt:96-152`](/rattle/snek_runner/src/job.rt#L96-L152)).
   - Have `snek_runner` stage proof steps directly in fresh read-only temp directories (with `env_clear()`, symlinks to `stdlib`/`rattle`, and copied read-only inputs) and exec `stdlib/rattle` directly so that for steps run by an installed `snek_runner` on `x86_64-linux`, no bug in Rust `snek/src/sandbox*.rs` can forge a `proven` verdict (explicitly documenting that bootstrapping `snek_runner` itself via `SNEK_RUNNER=rust` in `snek/src/runner/setup.rs` and `aarch64-linux` proving while Rust `snek` decides remain trusted).
   - For non-proof steps that still invoke `worker` (`print`, `interpret`, `tests`, `image`), compute `disk::hash(&host.worker)` inside `snek_runner` and fold that hash into `Sealed::digest()` instead of accepting an unverified `host.code` string from stdin.
   - Update [`rattle/snek_builds/src/programs.rt`](/rattle/snek_builds/src/programs.rt#L63-L296) and [`rattle/snek_builds/src/runs.rt`](/rattle/snek_builds/src/runs.rt#L74-L78) to drop deleted `bash /ours/{print,interpret}.sh`, `python3 -I /ours/steps.py`, and `/proofs/`/`/tests/` paths and match the current staged runner; clean up stale references in [`snek/src/simulate.rs:74-81`](/snek/src/simulate.rs#L74-L81) and [`snek/src/main.rs:1125`](/snek/src/main.rs#L1125).

2. **Restore `--untracked` incremental proof caching**
   - Re-enable `--untracked` on proof commands ([`snek/src/plan.rs:687-715`](/snek/src/plan.rs#L687-L715), [`rattle/snek_plan/src/covers.rt:205-248`](/rattle/snek_plan/src/covers.rt#L205-L248)) so editing a comment or internal body in a leaf crate does not invalidate `contracts`/`theorem`/`typing`/`verdict` for every dependent crate above it.
   - Remove the unnecessary transitive dependency source-expansion machinery added by `#525` and restore `silent 'test_program.theorem'` in [`rattle/test.sh:467-480`](/rattle/test.sh#L467-L480).

3. **Fix process-tree teardown and unify with `snek/src/tester/process.rs`**
   - Eliminate the post-reap PID/PGID-reuse `SIGKILL` race in [`snek/src/sandbox/process.rs:173-200`](/snek/src/sandbox/process.rs#L173-L200), [`snek/src/sandbox/run.rs:166-179`](/snek/src/sandbox/run.rs#L166-L179), and [`snek/src/runner.rs:294-300`](/snek/src/runner.rs#L294-L300): never kill `self.id` after `child.wait()`/`wait4()` has already reaped the PID (disarm the guard once reaped, or kill before reaping, and use `PR_SET_CHILD_SUBREAPER` / owned process groups so grandchildren cannot escape).
   - Fix [`snek/src/unix.rs:79-111`](/snek/src/unix.rs#L79-L111) so `ESRCH` (`raw_os_error() == Some(libc::ESRCH)`) while reading `/proc/{pid}/task` or calling `kill(2)` is treated as an already-exited task rather than aborting before killing a single PID.
   - Fix Windows timeout hangs in [`snek/src/sandbox/process.rs:173-204`](/snek/src/sandbox/process.rs#L173-L204) by terminating the child process (`child.kill()` or Job Object) when `recv_timeout` expires instead of relying on a `#[cfg(unix)]`-only `Group::drop`.
   - Remove the fake `#[cfg(not(target_os = "linux"))] false` no-op in `inherited_process_group()` ([`snek/src/sandbox/process.rs:28-36`](/snek/src/sandbox/process.rs#L28-L36)) so macOS tests honestly exercise or gate inherited-group behavior, and unify duplicated process-group helpers with [`snek/src/tester/process.rs`](/snek/src/tester/process.rs).

4. **Close staging races, cache holes, path/fd bugs, and `#470` / `#332` defects**
   - Add a gate lock around `work.<pid>.XXXXXX` creation vs `sweep_stale` in [`snek/src/sandbox.rs:228-278`](/snek/src/sandbox.rs#L228-L278) so concurrent `Sandbox::new` never deletes a live step workdir mid-staging.
   - Validate `relative(list)?` in [`snek/src/sandbox/run.rs:114`](/snek/src/sandbox/run.rs#L114), close or `FD_CLOEXEC` original fd 5 in [`snek/src/sandbox/worker.rs:72-77`](/snek/src/sandbox/worker.rs#L72-L77), add an RAII drop guard to `Cores::using` ([`snek/src/cores.rs:50-54`](/snek/src/cores.rs#L50-L54)), and stop mutating `~/.cache/rattle2` in-place with recursive `chmod 0o555`/`0o444` ([`snek/src/sandbox.rs:82-85`](/snek/src/sandbox.rs#L82-L85)).
   - Fix [`snek/src/checked.rs:38-80`](/snek/src/checked.rs#L38-L80) and [`snek/src/store/collect.rs:171-177`](/snek/src/store/collect.rs#L171-L177) so `snek cache prune --cache-gb` invalidates `checked/` (and `Tree::of` verifies referenced `steps/`/`objects/` rather than only `mir/`), preventing `snek prove --check` from exiting `0` against an empty proof cache.
   - Make runner installation atomic via directory rename in [`snek/src/runner/setup.rs:163-166`](/snek/src/runner/setup.rs#L163-L166), pass `inputs` (not `&crates`) to `asks.note` for `Mode::Tests` in [`snek/src/main.rs:647-648`](/snek/src/main.rs#L647-L648), include `snek/src/unix.rs` in `SNEK_SANDBOX_DIGEST` ([`snek/build.rs:64-77`](/snek/build.rs#L64-L77)), and reconcile the full local dependency closure of `record` in [`snek/src/repo.rs:531`](/snek/src/repo.rs#L531) (unresolved Major finding from `#332`).

5. **Fix release-binary footguns, `#525` Windows regressions, `#472` tests, `#504` `linux32`, and `release.yml`**
   - Gate hidden `__scale` ([`snek/src/main.rs:1630-1657`](/snek/src/main.rs#L1630-L1657)) behind a non-default Cargo feature (`scale-stub`) and guard `remember()` / `copy_out()` ([`main.rs:942-965`](/snek/src/main.rs#L942-L965)) so it can never write fake `.tmp/proofs/*.mir` or `"was": "proven"` checkout records.
   - Remove the hardcoded `if program == "native_ffi"` branch from standalone [`snek/src/image.rs:36-78`](/snek/src/image.rs#L36-L78), stop mutating host `$CARGO_HOME` with `env_clear()` (preserving TLS/proxy vars or passing explicit config), and include host `cc`/`rustc` version digests in `Kind::Image` keys.
   - Fix `#525`'s three new Windows breakages: drop `_lock` before `dir: TempDir` in `Work` and close `lock` before `remove_dir_all` in `sweep_stale` ([`snek/src/sandbox.rs:236-262`](/snek/src/sandbox.rs#L236-L262)), and open `Cores::new` with `.create(true)` on non-Unix ([`snek/src/cores.rs:22-38`](/snek/src/cores.rs#L22-L38)).
   - Restore `#472`'s short/empty/concurrency unit tests for [`snek/src/sandbox/interpret.rs`](/snek/src/sandbox/interpret.rs) deleted from [`snek/src/cores/test.rs`](/snek/src/cores/test.rs).
   - Make [`snek/src/tester/cli.rs:58-68`](/snek/src/tester/cli.rs#L58-L68) probe `linux32 true` lazily only when `armv7` is targeted, not on every `snek test` call on non-Nix ARM64 Linux.
   - Add an explicit opt-out flag/env (e.g., `SNEK_STANDALONE_PROVE=0`) to [`snek/tests/standalone.sh:78-81`](/snek/tests/standalone.sh#L78-L81) and set it in [`.github/workflows/release.yml:69-82`](/.github/workflows/release.yml#L69-L82) so hosted GitHub Actions release runners (`ubuntu-24.04`, `ubuntu-24.04-arm`, 16 GB RAM) verify standalone extraction and translation without attempting from-scratch Rattle proofs (shared with [`/quest/m19/snek-multi-arch-proving.md`](/quest/m19/snek-multi-arch-proving.md); full standalone proving runs in `just ci` on `azure-x64` and `azure-arm`).

6. **Verification (proven vs tested)**
   - **Proven:** 64-bit Rattle MIR of updated `snek_runner`, `snek_builds`, and `snek_plan` (`just mir --upload snek_runner snek_builds snek_plan` and `just prove` on `x86_64` Linux).
   - **Tested only:** Rust staging/process-tree/cache/Windows fixes (`just ci` on `x86_64` Linux, `snek/tests/standalone.sh`, `cargo test -p snek` on macOS and Windows 11, and regression tests for `ESRCH`, post-reap kill safety, `sweep_stale` concurrency, `cache prune --cache-gb 0` followed by `prove --check`, and `interpret.rs` short/empty cases).

## Hosts

- linux - proves `snek_runner`/`snek_builds`/`snek_plan` and runs `just ci`
- x86_64 - runs Rattle proofs and `just mir --upload`
- windows - verifies `Work`/`sweep_stale`/`Cores::new` and timeout teardown on Windows 11

## Related

- [Fix snek Windows cache lease locking, drop order, and store tests](/quest/m9/snek-windows-store.md) - owns `snek/src/store.rs` Windows locking and Unix test gating (`#524`)
- [snek-v0.1.1 release](https://github.com/kixel-ai/rattle2/releases/tag/snek-v0.1.1) - shipped `#525`'s bwrap-free staged runner before these hardening fixes
- [Release snek-v0.2.0 with bwrap-free ARM64 Linux proving](/quest/m19/release-snek-v0-2-0.md) - gated on this quest
