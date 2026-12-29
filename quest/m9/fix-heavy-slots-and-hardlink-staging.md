# [S] Fix HeavySlots bypass, hard-link chmod, and --jobs interpreter scaling

## Goal

Close three concurrency and staging regressions introduced by PR [#668](https://github.com/kixel-ai/snek/pull/668):

1. **Enforce the host-wide `HeavySlots` cap across concurrent `snek` processes:** revert the `local == 0` bypass in [`snek/src/heavy.rs`](/snek/src/heavy.rs) so N parallel `snek` processes cannot each skip `flock` and run N heavy AnTT proofs simultaneously, and ground `host_slots()`'s slot formula in measured AnTT RSS/CPU instead of the uncited `cpus / 7` magic divisor.
2. **Stop mutating or dirtying shared hard-linked cache inodes:** ensure [`snek/src/sandbox.rs`](/snek/src/sandbox.rs) (`Work::executable()`, `freeze()`) and [`rattle/snek_runner/process.c`](/rattle/snek_runner/process.c) (`freeze_proof_files()`, `freeze_inputs_inner()`) never `chmod` hard-linked cache inodes in place (skip no-op `chmod` when the mode already matches `0444`/`0555`, and break any `nlink > 1` hard link via copy if `+x` must be added).
3. **Fix `--jobs` interpreter-core scaling:** stop [`snek/src/jobs.rs`](/snek/src/jobs.rs) `interpreter_cores()` from scaling `--jobs N` by `heavy = 4` (so `snek prove --jobs 2` uses 2 interpreter cores, not 8).

Non-goals: rewriting `HeavySlots` onto a daemon or SysV semaphore, changing `QUEST_WORKERS` cap semantics for proof budgets, or adding an OS mount namespace around staged work directories.

## Plan

Decided 2026-12-29 (maintainer, `/quest-plan` 24h PR audit):
- ✅ Revert `HeavySlots::acquire`'s `local == 0` bypass (`file: None` escape hatch) rather than keeping it: both callers ([`snek/src/drive.rs`](/snek/src/drive.rs) and [`snek/src/runner.rs`](/snek/src/runner.rs)) acquire a heavy slot strictly around leaf `stdlib/rattle` steps that never spawn nested `snek`, so self-deadlock cannot occur while the bypass breaks the host-wide RAM cap under N concurrent agents (rejected: keeping the `local == 0` escape hatch).

Implementation steps:

1. **Remove the `local == 0` bypass and ground `host_slots()` ([`snek/src/heavy.rs`](/snek/src/heavy.rs)):**
   - Delete the `local.compare_exchange(0, 1, ...)` escape hatch in `HeavySlots::acquire` so every process acquires an `flock` slot (while still waking promptly on `cancel()`). Update `Guard` to hold a non-optional `File` and drop unused `local` tracking if no longer needed.
   - Replace the uncited `cpus / 7` divisor in `host_slots()` with a documented, grounded formula tied to AnTT's measured peak RSS (~8 GiB per heavy proof) and thread parallelism (referencing the measured values in [`quest/m9/README.md`](/quest/m9/README.md) or measuring on the host), keeping `SNEK_HEAVY_SLOTS` as the explicit override.
   - Update unit tests in [`snek/src/heavy.rs`](/snek/src/heavy.rs) so a second `HeavySlots` instance sharing the same `heavy-slots` directory blocks until the first releases its `flock` rather than escaping with `file: None`, and verify cancellation unblocks waiting callers cleanly.

2. **Keep hard-linked cache inodes untouched ([`snek/src/sandbox.rs`](/snek/src/sandbox.rs), [`rattle/snek_runner/process.c`](/rattle/snek_runner/process.c)):**
   - In [`snek/src/sandbox.rs`](/snek/src/sandbox.rs):
     - In `freeze()`, check the existing file mode before calling `mode()` so already-frozen (`0444`/`0555`) hard-linked cache inputs do not incur redundant `chmod` calls that update shared inode `ctime`.
     - In `Work::executable()`, inspect `symlink_metadata()` before setting `0555`: if the file is already `0555`, do nothing; if it is not executable and has `nlink() > 1` (a hard link into a `0444` source/cache file), copy it to a private file and atomically replace the staged entry before setting `0555`.
   - In [`rattle/snek_runner/process.c`](/rattle/snek_runner/process.c) (`freeze_proof_files` and `freeze_inputs_inner`): skip `chmod(path, want)` when `(status.st_mode & 0777) == want` so hard-linked cache files are never `chmod`-ed. Keep `rattle/snek_runner/process_test.c` verifying hard-link inode preservation (`nlink`, mode, and unchanged source mode).

3. **Fix `interpreter_cores` under `--jobs` / `SNEK_JOBS` ([`snek/src/jobs.rs`](/snek/src/jobs.rs), [`snek/src/sandbox.rs`](/snek/src/sandbox.rs), [`snek/src/main.rs`](/snek/src/main.rs)):**
   - Stop passing `proof_budget` (`jobs * 4`) straight into `interpreter_cores()`: when `--jobs N` or `SNEK_JOBS=N` is set, size interpreter cores to `N` (matching `workers()`), and when only `QUEST_WORKERS` is set, cap by `QUEST_WORKERS.min(available)`. Add regression unit tests in [`snek/src/jobs.rs`](/snek/src/jobs.rs).

4. **Verification (proven vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs for `rattle/snek_runner` (conditional on `snek_runner.verdict.axioms`) and all repository crates are unchanged (re-run `just mir --upload snek_runner` only if `snek_runner`'s MIR or `sources.sha256` changes).
   - **Tested only:** Unit tests for cross-process `HeavySlots` contention and cancellation, hard-link inode preservation under `Work::executable()` / `freeze()` / `process_test.c`, `interpreter_cores()` under `--jobs`/`SNEK_JOBS`/`QUEST_WORKERS`, `rattle/test_runner.sh`, and `just ci`.

## Related

- [snek prove: honor QUEST_WORKERS / --jobs instead of hardcoding JOBS=5 (BUDGET=20)](https://github.com/kixel-ai/snek/issues/644) - original concurrency cap issue
- [Add SNEK_JOBS / QUEST_WORKERS caps, flock heavy-step pool, and hard-link staging](https://github.com/kixel-ai/snek/pull/668) - culprit PR

## Hosts

- linux - exercises `HeavySlots`, `snek_runner/process.c`, `rattle/test_runner.sh`, and `just ci`
