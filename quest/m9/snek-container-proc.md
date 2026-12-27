# [M] Run snek, snek_runner, and sandbox.sh without mounting procfs inside Linux containers

## Goal

`snek`, `rattle/snek_runner`, and container-safe `rattle/sandbox.sh` callers run `find_libraries`, sealed proof/print/test/interpret steps, and `snek_runner`'s foreign-image C link inside `systemd-nspawn` and `ProtectProc`/`ProtectKernelTunables` Linux containers without mounting a fresh procfs, keeping one universal cache digest and without weakening the sandbox guarantee that no step reads host state or files outside its cache key.

Non-goals: cutting the `snek-v0.1.1` release (tracked separately in [`/quest/m9/release-snek-v0-1-1.md`](/quest/m9/release-snek-v0-1-1.md)), verifying `moq-dev/kodecs#642` downstream, or making `snek bench` benchmarks (`Kind::Count` and `Kind::Time`) or default `rattle/sandbox.sh` callers run without kernel procfs.

## Plan

Decided 2026-12-26 (verified empirically inside a simulated container via outer `bwrap --bind / / --dev /dev --proc /proc --ro-bind /proc/sys /proc/sys -- ...`, which reproduces Linux's `fs_fully_visible()` `EPERM`):

- ✅ **One universal synthetic read-only `/proc` for all sealed steps, with no runtime fallback or setup-time probe** (rejected: `--ro-bind /proc /proc`, which leaks host/container PIDs, `/proc/sys`, `/proc/self/environ`, and host procfs state outside the cache key; rejected: a setup-time probe choosing between `--proc /proc` and synthetic `/proc`, which would split `Sealed::digest()` into two incompatible cache worlds and complicate `snek_runner`'s wire protocol).
  - Rattle/AnTT source audit confirms the only hard `/proc` read is `File::open("/proc/self/exe")` in `antt-elab/src/artifact.rs` (for the ELF build ID); `antt-meter` (`/proc/self/status`, `/proc/self/limits`, `/proc/meminfo`, `/proc/self/cgroup`) and `antt-text` (`/proc/self/limits`) degrade cleanly to `None`.
  - Mounting `--tmpfs /proc --dir /proc/self --symlink /stdlib/rattle /proc/self/exe --remount-ro /proc` is strictly more isolated and deterministic than `--proc /proc`, keeps one identical `Sealed::digest()` across bare metal, `systemd-nspawn`, `ProtectProc=invisible`/`ProtectKernelTunables=yes`, GitHub-hosted runners, `x86_64-linux`, and `aarch64-linux`, and passes every Rattle step (`interface`, `bodies`, `contracts`, `theorem`, `typing`, `verdict --mir`, `verdict` executable, `trial`, `build --unproved`, `test-list`, `expand`, `object`, `imports`, `shims`, `link`, `entry`, `marks`), `steps.py` (`mirtext`, `interpret`, `join`), `lines/make.py`, `run_tests.sh`, `interpret.sh` (`nproc` uses `sched_getaffinity`), `python3 -I`, `cc`, and verdict executables.
- ✅ **Omit `--proc /proc` in `find_libraries` (`ldconfig`)**: empirically produces a byte-identical `ld.so.cache` inside the simulated container while seeing zero `/proc`.
- ✅ **Remove bash process substitution from [`rattle/print.sh`](/rattle/print.sh)**: under synthetic `/proc`, `/dev/fd` (which `bwrap --dev /dev` symlinks to `/proc/self/fd`) is dangling, so `mapfile -t conversions < <(...)` at line 25 fails with `/dev/fd/63: No such file or directory`; redirecting `grep` to `"$work/conversions.txt"` removes the `/dev/fd` dependency completely.
- ✅ **Benchmarks always run with a real procfs, failing loudly in containers** (maintainer decision 2026-12-26; rejected: running `Kind::Time` under synthetic `/proc`, falling back from `Kind::Count` to `--wall`, or skipping counts): both `Kind::Count` (`snek bench` Callgrind instruction counts, which requires `/proc/self/maps`) and `Kind::Time` (`snek bench --wall`) append `--proc /proc` in `Sandbox::run` (neither runs via `snek_runner` or produces a proof claim). On hosts that permit mounting procfs, appending `--proc /proc` empirically overrides the earlier synthetic `/proc`; inside a container that refuses it, both fail loudly with a clear error explaining that benchmarks require a real procfs and never fall back or skip.
- ✅ **[`rattle/sandbox.sh`](/rattle/sandbox.sh) keeps `--proc /proc` as its default, with `--synthetic-proc` to opt in** (maintainer decision 2026-12-26; rejected: flipping the default to synthetic `/proc` and annotating every procfs-dependent caller): omit `--proc /proc` unconditionally from `rattle/sandbox.sh`'s `ldconfig` cache step (line 86), keep `--proc /proc` as the default for the main sandbox (line 103) so all unlisted callers remain unchanged, and add an explicit `--synthetic-proc` flag that mounts `--tmpfs /proc --dir /proc/self --symlink /stdlib/rattle /proc/self/exe --remount-ro /proc`. Opt in [`rattle/snek_runner/image.sh`](/rattle/snek_runner/image.sh) (the only `rattle/sandbox.sh` caller on the standalone `snek` / PR #470 `snek toolchain` CI path that hit `#507`) and [`rattle/test.sh`](/rattle/test.sh) (which exercises `rattle/sandbox.sh` beside `snek`).

### Implementation steps

1. **`find_libraries` without `/proc`:**
   - Remove `"--proc", "/proc"` from `find_libraries` in [`snek/src/sandbox.rs`](/snek/src/sandbox.rs) and its shell twin in [`rattle/sandbox.sh`](/rattle/sandbox.sh).
2. **Universal synthetic read-only `/proc` in `Sealed::new` (Rust + Rattle in lockstep):**
   - In [`snek/src/sandbox.rs`](/snek/src/sandbox.rs) (`Sealed::new`) and [`rattle/snek_runner/src/seal.rt`](/rattle/snek_runner/src/seal.rt) (`Sealed::new`), replace `"--proc", "/proc", "--dev", "/dev"` with the exact same sequence:
     `"--tmpfs", "/proc", "--dir", "/proc/self", "--symlink", "/stdlib/rattle", "/proc/self/exe", "--remount-ro", "/proc", "--dev", "/dev"`.
   - Every word goes through `it.say(...)` so all mount arguments are included in `Sealed::digest()`, and both Rust `snek` and `rattle/snek_runner` compute the exact same sandbox digest.
   - In `Sandbox::run` ([`snek/src/sandbox.rs`](/snek/src/sandbox.rs)), when `matches!(step.kind, Kind::Count | Kind::Time)`, append `"--proc", "/proc"` after `&self.sealed.words`, and fail loudly with a clear error explaining that benchmarks require mounting a real procfs if bwrap refuses it (never falling back or skipping).
3. **Eliminate `/dev/fd` use in [`rattle/print.sh`](/rattle/print.sh):**
   - Replace `mapfile -t conversions < <(grep -E "^$crate::(.*::)?impl-(TryFrom|From)-.*::(try_)?from\$" "$work/list.txt" || true)` with writing to `"$work/conversions.txt"` and reading `mapfile -t conversions <"$work/conversions.txt"`.
   - Because `rattle/print.sh` is hashed into committed `rattle/*/mir/sources.sha256` across all 78 translated programs (and changing `Sealed::digest()` invalidates local step caches once), refresh committed `sources.sha256` via `just mir --upload` (expecting unchanged `rpkg.sha256` digests and updated `rattle/print.sh` lines in `sources.sha256`).
4. **Add `--synthetic-proc` opt-in to [`rattle/sandbox.sh`](/rattle/sandbox.sh):**
   - Keep `--proc /proc` as the default at line 103 of [`rattle/sandbox.sh`](/rattle/sandbox.sh) so every unlisted caller keeps kernel procfs unchanged.
   - Add a `--synthetic-proc` option that mounts `--tmpfs /proc --dir /proc/self --symlink /stdlib/rattle /proc/self/exe --remount-ro /proc` instead, and pass `--synthetic-proc` from [`rattle/snek_runner/image.sh`](/rattle/snek_runner/image.sh) and [`rattle/test.sh`](/rattle/test.sh).
5. **Re-prove `rattle/snek_runner` and coordinate with PR #470:**
   - Re-prove `rattle/snek_runner` (whose [`snek.toml`](/rattle/snek_runner/snek.toml) tracks `rattle/sandbox.sh` in `[foreign].sources`) and run `just test-runner`.
   - If [PR #470](https://github.com/kixel-ai/rattle2/pull/470) (`snek_runner` by default) has landed first, also verify `snek toolchain` builds and exercises the bundled native runner inside the simulated container.
6. **Tests and negative isolation verification:**
   - Update unit tests in [`snek/src/sandbox/test.rs`](/snek/src/sandbox/test.rs) for the new `Sealed` words and digest coverage.
   - Add integration coverage (in `snek/src/sandbox/test.rs` and/or [`rattle/test.sh`](/rattle/test.sh)) that wraps inner `snek` / `rattle/sandbox.sh` calls inside the simulated container (`bwrap --bind / / --dev /dev --proc /proc --ro-bind /proc/sys /proc/sys -- ...`) and verifies:
     1. `find_libraries` succeeds inside the container and emits a byte-identical `ld.so.cache` to an unconfined run.
     2. End-to-end `snek prove --write` (covering `theorem`, `verdict`, `print.sh`, `interpret.sh`, and `rattle/snek_runner`) succeeds inside the container with the exact same `Sealed::digest()` as outside.
     3. **Negative isolation checks:** inside a sealed step, `/proc` contains only `/proc/self/exe -> /stdlib/rattle`, host PIDs (`/proc/1`, parent PID) and `/proc/sys`, `/proc/meminfo`, `/proc/self/environ` do not exist, writes under `/proc` and `/proc/self` fail with `EROFS`, and `--unshare-pid` isolates PIDs.
     4. **Fail-loud checks:** `Kind::Count`, `Kind::Time`, and default `rattle/sandbox.sh` (without `--synthetic-proc`) fail loudly inside the simulated container instead of falling back, skipping, or running unsandboxed, while `rattle/sandbox.sh --synthetic-proc` succeeds.
   - State clearly in validation what is **proven** (Rattle MIR of `snek_runner` and re-proved crates) vs **tested only** (`bwrap` isolation, `find_libraries`, `print.sh`, `sandbox.sh`, container simulation).
   - Run `nix develop --command quest gate just ci`, `just test-runner`, and `just test-standalone`.

## Closes

- [snek: bwrap --proc /proc fails with EPERM inside Linux CI containers (systemd-nspawn / ProtectKernelTunables)](https://github.com/kixel-ai/rattle2/issues/507)

## Related

- [Release snek-v0.1.1 with container-safe sandbox](/quest/m9/release-snek-v0-1-1.md) - cuts the release after this quest lands so downstream repos can pick up the fix
- [Let the native runner decide by default](/quest/m12/snek-native-rattle.md) - [PR #470](https://github.com/kixel-ai/rattle2/pull/470) makes `rattle/snek_runner` the default on `x86_64-linux` and bundles `rattle/sandbox.sh`
- [Enable native aarch64-linux proving, mir --upload, and sandboxing in snek and Nix](/quest/m19/snek-multi-arch-proving.md) - extends the same `/stdlib/rattle` synthetic `/proc` sandbox to `aarch64-linux`
- [Retire kodecs_h265 and rbsp shadow ports after kodecs graduation](/quest/m9/graduate/retire-kodecs-h265.md) - downstream `moq-dev/kodecs#642` is unblocked once `snek-v0.1.1` ships
- [`kixel-ai/dotfiles#1776`](https://github.com/kixel-ai/dotfiles/issues/1776) - host CI runner tracking issue linking `#507`

## Hosts

- linux - reproduces `bwrap` user-namespace `fs_fully_visible()` `EPERM` and proves `snek_runner` and all 78 translated crates
- x86_64
