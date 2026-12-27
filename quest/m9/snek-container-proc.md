# [M] Run snek, snek_runner, and sandbox.sh without mounting procfs inside Linux containers

## Goal

`snek`, `rattle/snek_runner`, and `rattle/sandbox.sh` run `find_libraries`, sealed proof/print/test/interpret steps, and foreign-image C links inside `systemd-nspawn` and `ProtectProc`/`ProtectKernelTunables` Linux containers without mounting a fresh procfs, keeping one universal cache digest and without weakening the sandbox guarantee that no step reads host state or files outside its cache key.

Non-goals: cutting the `snek-v0.1.1` release (tracked separately in [`/quest/m9/release-snek-v0-1-1.md`](/quest/m9/release-snek-v0-1-1.md)), verifying `moq-dev/kodecs#642` downstream, or making Valgrind Callgrind (`snek bench` without `--wall`) or `rustc`/`cargo` builds run without kernel procfs.

## Plan

Decided 2026-12-26 (verified empirically inside a simulated container via outer `bwrap --bind / / --dev /dev --proc /proc --ro-bind /proc/sys /proc/sys -- ...`, which reproduces Linux's `fs_fully_visible()` `EPERM`):

- ✅ **One universal synthetic read-only `/proc` for all sealed steps, with no runtime fallback or setup-time probe** (rejected: `--ro-bind /proc /proc`, which leaks host/container PIDs, `/proc/sys`, `/proc/self/environ`, and host procfs state outside the cache key; rejected: a setup-time probe choosing between `--proc /proc` and synthetic `/proc`, which would split `Sealed::digest()` into two incompatible cache worlds and complicate `snek_runner`'s wire protocol).
  - Rattle/AnTT source audit confirms the only hard `/proc` read is `File::open("/proc/self/exe")` in `antt-elab/src/artifact.rs` (for the ELF build ID); `antt-meter` (`/proc/self/status`, `/proc/self/limits`, `/proc/meminfo`, `/proc/self/cgroup`) and `antt-text` (`/proc/self/limits`) degrade cleanly to `None`.
  - Mounting `--tmpfs /proc --dir /proc/self --symlink /stdlib/rattle /proc/self/exe --remount-ro /proc` is strictly more isolated and deterministic than `--proc /proc`, keeps one identical `Sealed::digest()` across bare metal, `systemd-nspawn`, `ProtectProc=invisible`/`ProtectKernelTunables=yes`, GitHub-hosted runners, `x86_64-linux`, and `aarch64-linux`, and passes every Rattle step (`interface`, `bodies`, `contracts`, `theorem`, `typing`, `verdict --mir`, `verdict` executable, `trial`, `build --unproved`, `test-list`, `expand`, `object`, `imports`, `shims`, `link`, `entry`, `marks`), `steps.py` (`mirtext`, `interpret`, `join`), `lines/make.py`, `run_tests.sh`, `interpret.sh` (`nproc` uses `sched_getaffinity`), `bench/time.py`, `python3 -I`, `cc`, and verdict executables.
- ✅ **Omit `--proc /proc` in `find_libraries` (`ldconfig`)**: empirically produces a byte-identical `ld.so.cache` inside the simulated container while seeing zero `/proc`.
- ✅ **Remove bash process substitution from [`rattle/print.sh`](/rattle/print.sh)**: under synthetic `/proc`, `/dev/fd` (which `bwrap --dev /dev` symlinks to `/proc/self/fd`) is dangling, so `mapfile -t conversions < <(...)` at line 25 fails with `/dev/fd/63: No such file or directory`; redirecting `grep` to `"$work/conversions.txt"` removes the `/dev/fd` dependency completely.
- ✅ **Explicit `--proc /proc` opt-in only for the non-proof callers empirically proven to require kernel procfs** (failing loud with `EPERM` inside containers rather than falling back):
  - `Kind::Count` (`snek bench` Callgrind, which fails with `aspacem Valgrind: FATAL: can't open /proc/self/maps` under synthetic `/proc`, and never runs via `snek_runner`): append `--proc /proc` in `Sandbox::run` only for `Kind::Count` (empirically verified to override the earlier synthetic `/proc` on hosts that permit it), and surface a clear hint pointing to `snek bench --wall` on proc mount failure.
  - [`rattle/sandbox.sh`](/rattle/sandbox.sh): default to the same synthetic read-only `/proc` (so `rattle/snek_runner/image.sh`, `rattle/test.sh`, `steps.py`, verdict runs, and `perf stat` callers `parity/flate/native.py` and `mir2llvm/bench/bench.py` — empirically verified to work under synthetic `/proc` — all work inside containers), and add an explicit `--proc` flag (auto-enabled by `--build`) for the seven callers empirically verified to require real kernel procfs: `--build` (`bootstrap.sh`, `stdlib.sh`, `stdlib32/run.sh`, where `rustc`'s `lld-wrapper` fails on `/proc/self/exe -> /stdlib/rattle`), [`rattle/native_cargo.sh`](/rattle/native_cargo.sh), `run()` in [`rattle/corpus.py`](/rattle/corpus.py) (`rustc`), the `bench` arm of [`rattle/corpus/third_party.sh`](/rattle/corpus/third_party.sh) (`/proc/cpuinfo` and `rustc`), line 54 of [`rattle/first_programs.sh`](/rattle/first_programs.sh) (running `-Zsanitizer=address` binaries, where LeakSanitizer empirically fails at exit with `Can't open /proc/2/task for reading`), [`rattle/lockdown/test.sh`](/rattle/lockdown/test.sh) (`/proc/self/status`, `/proc/thread-self/status`), and [`rattle/native_relay/run.sh`](/rattle/native_relay/run.sh) (`/proc/{pid}/status`, `/proc/{pid}/task/*/status`).

### Implementation steps

1. **`find_libraries` without `/proc`:**
   - Remove `"--proc", "/proc"` from `find_libraries` in [`snek/src/sandbox.rs`](/snek/src/sandbox.rs) and its shell twin in [`rattle/sandbox.sh`](/rattle/sandbox.sh).
2. **Universal synthetic read-only `/proc` in `Sealed::new` (Rust + Rattle in lockstep):**
   - In [`snek/src/sandbox.rs`](/snek/src/sandbox.rs) (`Sealed::new`) and [`rattle/snek_runner/src/seal.rt`](/rattle/snek_runner/src/seal.rt) (`Sealed::new`), replace `"--proc", "/proc", "--dev", "/dev"` with the exact same sequence:
     `"--tmpfs", "/proc", "--dir", "/proc/self", "--symlink", "/stdlib/rattle", "/proc/self/exe", "--remount-ro", "/proc", "--dev", "/dev"`.
   - Every word goes through `it.say(...)` so all mount arguments are included in `Sealed::digest()`, and both Rust `snek` and `rattle/snek_runner` compute the exact same sandbox digest.
   - In `Sandbox::run` ([`snek/src/sandbox.rs`](/snek/src/sandbox.rs)), when `step.kind == Kind::Count`, append `"--proc", "/proc"` after `&self.sealed.words`, and add context suggesting `snek bench --wall` if bwrap fails to mount procfs.
3. **Eliminate `/dev/fd` use in [`rattle/print.sh`](/rattle/print.sh):**
   - Replace `mapfile -t conversions < <(grep -E "^$crate::(.*::)?impl-(TryFrom|From)-.*::(try_)?from\$" "$work/list.txt" || true)` with writing to `"$work/conversions.txt"` and reading `mapfile -t conversions <"$work/conversions.txt"`.
   - Because `rattle/print.sh` is hashed into committed `rattle/*/mir/sources.sha256` across all 78 translated programs (and changing `Sealed::digest()` invalidates local step caches once), refresh committed `sources.sha256` via `just mir --upload` (expecting unchanged `rpkg.sha256` digests and updated `rattle/print.sh` lines in `sources.sha256`).
4. **Update [`rattle/sandbox.sh`](/rattle/sandbox.sh) and its `--proc` callers:**
   - Default line 103 of [`rattle/sandbox.sh`](/rattle/sandbox.sh) to `--tmpfs /proc --dir /proc/self --symlink /stdlib/rattle /proc/self/exe --remount-ro /proc`.
   - Add a `--proc` option (also implied by `--build`) that selects `--proc /proc` instead, and pass `--proc` in [`rattle/native_cargo.sh`](/rattle/native_cargo.sh), `run()` of [`rattle/corpus.py`](/rattle/corpus.py), the `bench` branch of [`rattle/corpus/third_party.sh`](/rattle/corpus/third_party.sh), the final `run.sh` invocation in [`rattle/first_programs.sh`](/rattle/first_programs.sh), [`rattle/lockdown/test.sh`](/rattle/lockdown/test.sh), and [`rattle/native_relay/run.sh`](/rattle/native_relay/run.sh). (An exhaustive audit of all remaining `rattle/sandbox.sh` callers — including `perf stat` in [`parity/flate/native.py`](/parity/flate/native.py) and [`mir2llvm/bench/bench.py`](/mir2llvm/bench/bench.py), empirically tested under synthetic `/proc` — confirmed none need real procfs.)
5. **Re-prove `rattle/snek_runner` and coordinate with PR #470:**
   - Re-prove `rattle/snek_runner` (whose [`snek.toml`](/rattle/snek_runner/snek.toml) tracks `rattle/sandbox.sh` in `[foreign].sources`) and run `just test-runner`.
   - If [PR #470](https://github.com/kixel-ai/rattle2/pull/470) (`snek_runner` by default) has landed first, also verify `snek toolchain` builds and exercises the bundled native runner inside the simulated container.
6. **Tests and negative isolation verification:**
   - Update unit tests in [`snek/src/sandbox/test.rs`](/snek/src/sandbox/test.rs) for the new `Sealed` words and digest coverage.
   - Add integration coverage (in `snek/src/sandbox/test.rs` and/or [`rattle/test.sh`](/rattle/test.sh)) that wraps inner `snek` / `rattle/sandbox.sh` calls inside the simulated container (`bwrap --bind / / --dev /dev --proc /proc --ro-bind /proc/sys /proc/sys -- ...`) and verifies:
     1. `find_libraries` succeeds inside the container and emits a byte-identical `ld.so.cache` to an unconfined run.
     2. End-to-end `snek prove --write` (covering `theorem`, `verdict`, `print.sh`, `interpret.sh`, and `rattle/snek_runner`) succeeds inside the container with the exact same `Sealed::digest()` as outside.
     3. **Negative isolation checks:** inside a sealed step, `/proc` contains only `/proc/self/exe -> /stdlib/rattle`, host PIDs (`/proc/1`, parent PID) and `/proc/sys`, `/proc/meminfo`, `/proc/self/environ` do not exist, writes under `/proc` and `/proc/self` fail with `EROFS`, and `--unshare-pid` isolates PIDs.
     4. **Fail-loud checks:** `Kind::Count` and `rattle/sandbox.sh --proc` fail loudly inside the simulated container instead of falling back to `--ro-bind /proc /proc` or running unsandboxed.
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
