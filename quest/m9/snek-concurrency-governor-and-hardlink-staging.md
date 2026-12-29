# [M] Add configurable SNEK_JOBS concurrency cap and hard-link proof staging

## Goal

Eliminate both multi-agent CPU/RAM oversubscription (where `emit`, `snek test`, `snek ffi pack`, and `mir2llvm-web` each independently fan out to all 128 host cores) and hardcoded solo-host ceilings (`snek prove` fixed at `JOBS = 5`), and replace full-file byte copies during proof staging with hard links:

1. Add a shared `--jobs` / `SNEK_JOBS` concurrency setting (defaulting to current safe limits when unset, and respecting inherited `CARGO_BUILD_JOBS` where appropriate) across `snek prove`, `snek test`, `snek ffi pack`, `mir2llvm`, `mir2llvm-web`, `mir2llvm-tv`, and [`quest.toml`](/quest.toml) `[tests.emit]`.
2. Replace read+write byte copies of immutable inputs (`0o444`/`0o555`) in [`snek/src/sandbox.rs`](/snek/src/sandbox.rs) and [`rattle/snek_runner/src/job.rt`](/rattle/snek_runner/src/job.rt) with hard links (falling back to copy only on cross-device `EXDEV`), eliminating multi-megabyte RAM/disk copies on every proof step.

Non-goals: building an OS-level cgroup/scheduler daemon outside `snek`, changing Rattle's proof semantics or `snek_schedule`'s proven weighted scheduling algorithm, or altering `snek/src/sandbox.rs` lockless `work.*` directory reclamation (already landed in PR #636).

## Plan

1. **Configurable `SNEK_JOBS` across `snek`:**
   - Add a global `--jobs <N>` / `SNEK_JOBS` option in [`snek/src/main.rs`](/snek/src/main.rs) (parsed as `NonZeroUsize`, failing loud on `0` or invalid values).
   - For `snek prove` / `snek check` ([`snek/src/drive.rs:33-39`](/snek/src/drive.rs#L33-L39), [`snek/src/main.rs:1023`](/snek/src/main.rs#L1023)): compute `budget = jobs.unwrap_or(drive::JOBS) * drive::HEAVY`, preserving the default `5 * 4 = 20` (~40 GB peak RAM) when unset while allowing multi-agent orchestrators to set `SNEK_JOBS=2` (or idle 500 GiB hosts to scale higher).
   - For `snek test` ([`snek/src/tester.rs:82-101`](/snek/src/tester.rs#L82-L101), [`snek/src/tester/scratch.rs:51`](/snek/src/tester/scratch.rs#L51)): size the FIFO jobserver tokens, `translators`, and per-target `lanes` from `SNEK_JOBS` (falling back to `CARGO_BUILD_JOBS`, then `available_parallelism()`), preventing each concurrent agent from minting 128 independent Cargo tokens.
   - For `snek ffi pack` ([`snek/src/ffi/pack.rs:590`](/snek/src/ffi/pack.rs#L590)): cap `build_native` worker threads with `SNEK_JOBS` (defaulting to `available_parallelism().min(jobs.len())`).

2. **Respect `SNEK_JOBS` across `mir2llvm`, `mir2llvm-tv`, and `quest.toml` `[tests.emit]`:**
   - [`quest.toml:993`](/quest.toml#L993) `[tests.emit]`: replace `xargs -P "$(nproc)"` with `xargs -P "${SNEK_JOBS:-$(nproc)}"` (and cap the default at `16` so one agent does not spawn 128 concurrent `snek rs emit` processes).
   - [`mir2llvm/tests/check.rs:351`](/mir2llvm/tests/check.rs#L351): honor `SNEK_JOBS` for `lanes` (keeping `(nproc / 2).clamp(2, 24)` as default).
   - [`mir2llvm/tests/run/engines.rs:76-78`](/mir2llvm/tests/run/engines.rs#L76-L78): honor `SNEK_JOBS` for `Room`'s concurrent Node/Bun limit and cap the default sensibly (e.g., `(nproc / 2).clamp(2, 16)`) so one agent cannot spawn 64 simultaneous V8/JSC processes (~32 GB RAM spike).
   - [`mir2llvm-tv/src/smt.rs:696`](/mir2llvm-tv/src/smt.rs#L696): allow `SNEK_JOBS` to scale solver `PAIRS` (defaulting to `4`, i.e., `pairs = (jobs / 2).max(1)` when `SNEK_JOBS` is set).

3. **Hard-link immutable inputs during proof staging:**
   - In [`snek/src/sandbox.rs:413-416`](/snek/src/sandbox.rs#L413-L416), replace `copy(&mut File::open(from)?, &mut file)?; mode(&to, 0o444)?;` with `fs::hard_link(&from, &to)` when `from` is already read-only (`0o444`/`0o555` in `store.scratch`), falling back to copy+`0o444` only on `ErrorKind::CrossesDevices` (or if `from` is writable). Ensure `thaw()` ([`sandbox.rs:281-293`](/snek/src/sandbox.rs#L281-L293)) continues `chmod`ing only directories (`0o700`), never files, so hard-linked cache objects remain immutable `0o444`/`0o555`.
   - In [`rattle/snek_runner/src/job.rt:104-123`](/rattle/snek_runner/src/job.rt#L104-L123) (`Job::direct`), replace `fs::read(shared.place(digest))` + `File::create` + `write_all` with a hard-link call via [`rattle/snek_runner/src/foreign.rt`](/rattle/snek_runner/src/foreign.rt) / [`process.c`](/rattle/snek_runner/process.c) (using POSIX `link(2)` with `EXDEV` copy fallback, and documenting + testing the new foreign contract alongside existing `process_test.c` axioms).
   - **Preserve read-only shared inodes in `snek_runner_thaw`:** update `thaw_inputs` in [`rattle/snek_runner/process.c:107-125`](/rattle/snek_runner/process.c#L107-L125) to `chmod` only directories (`0700`) and remove line 121's `chmod(path, 0600)` on regular files — otherwise thawing a direct step would mutate the shared `~/.cache/snek/unpacked/<digest>` inode to writable `0600` and strip execute bits across concurrent worktrees. Add a `process_test.c` case verifying a hard-linked input keeps its `0444`/`0555` mode across `snek_runner_thaw` while the stage directory is still removable.
   - Update [`docs/proving.md`](/docs/proving.md) ("Run only trusted projects" and "Trusted" bullets) to accurately document read-only hard links to immutable cache files (with copy fallback across filesystems) rather than full copies.
   - Note that editing `snek/src/sandbox.rs` and `rattle/snek_runner` updates `SNEK_SANDBOX_DIGEST` ([`snek/build.rs:78-88`](/snek/build.rs#L78-L88)) and requires re-proving `snek_runner` via `just mir snek_runner` / `just ci`.

4. **Verification (proven vs tested):**
   - **Proven:** `rattle/snek_runner` safety proof under its updated foreign `link(2)` axiom (re-proved with pinned Rattle via `just prove snek_runner` / `just mir`).
   - **Tested only:** Unit tests for `SNEK_JOBS` parsing/validation and propagation across `snek` + `mir2llvm`, hard-link staging + `EXDEV` fallback + read-only preservation in `snek/src/sandbox/test.rs`, `process_test.c` coverage for `link(2)` and `snek_runner_thaw` leaving hard-linked file modes untouched, `just test-runner`, and `just ci`.

## Related

- [Eliminate snek cache lock storms, checked-cache thrashing, and 18k-file rescans](/quest/m9/snek-cache-concurrency-and-pruning.md) - companion multi-agent cache concurrency quest
