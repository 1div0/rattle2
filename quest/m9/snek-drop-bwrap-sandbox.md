# [M] Drop bwrap sandboxing and Nix rattle-root from snek in favor of staged per-step temp directories

## Goal

Replace `bwrap`, `step.sh`, and Nix `rattle-root` across [`snek`](/snek), [`rattle/snek_runner`](/rattle/snek_runner), foreign image linking (`snek/src/image.rs`, `rattle/snek_runner/image.sh`, `rattle/native_ffi/image.sh`), and `packages.*.snek` in [`flake.nix`](/flake.nix) with a pure-Rust direct step runner using fresh per-step read-only staged temporary directories and a cleared environment (`env_clear()`), so `snek prove`, `check`, `test`, and `bench --wall` run natively inside Linux containers (`systemd-nspawn` / `ProtectProc`), on non-Nix Linux hosts, and on macOS with zero `bwrap`, zero `/proc` mount errors, and zero `SNEK_RATTLE_ROOT` / Nix requirement.

Non-goals: removing `bwrap` from [`rattle/sandbox.sh`](/rattle/sandbox.sh) for untrusted third-party corpora (`rattle/corpus/third_party.sh`, `parity/crypto/src/driver.rs`, which keep `--empty-home`/`--proofs-in` networkless `bwrap` isolation), `--build` FHS builds (`rattle/bootstrap.sh`, `rattle/stdlib.sh`, `rattle/stdlib32/run.sh`, which keep `rattle-bootstrap-root`), or [`rattle/native_bench.sh`](/rattle/native_bench.sh) (which runs an unproved Rattle binary via `rattle/native_cargo.sh` inside `rattle/sandbox.sh`), making Callgrind instruction-count `snek bench` work without Nix `valgrind` (`snek/src/measure.rs`), cutting a `snek` release (tracked in [`/quest/m9/release-snek-v0-1-1.md`](/quest/m9/release-snek-v0-1-1.md) and [`/quest/m19/release-snek-v0-2-0.md`](/quest/m19/release-snek-v0-2-0.md)), or adding `aarch64-linux`/`aarch64-darwin` compiler bundles (owned by `m19`).

## Plan

Decided 2026-12-26 (maintainer, `/quest-plan`):
- ✅ Drop `bwrap` sandboxing and Nix `rattle-root` from `snek` everywhere in favor of staged per-step read-only temp directories + cleared environment (`env_clear()`), retiring the `bwrap` synthetic-`/proc` workaround (`m9/snek-container-proc.md`) while preserving `bwrap` inside `rattle/sandbox.sh` for untrusted third-party programs and `--build` FHS builds (rejected: keeping Linux `bwrap` in `snek` with synthetic `/proc`; adding macOS `sandbox-exec` Seatbelt profiles).

Implementation steps:

1. **Direct pure-Rust staged-tempdir runner in [`snek/src/sandbox.rs`](/snek/src/sandbox.rs) and [`snek/src/plan.rs`](/snek/src/plan.rs):**
   - Replace `bwrap`, `find_libraries` (`ld.so.cache`), `nix/rattle-root.nix` lookup, and shell wrapper scripts (`step.sh`, `print.sh`, `interpret.sh`, `steps.py` invocations from `snek`) with direct Rust process execution inside `snek` so steps require **no external `bash`, `python3`, `grep`, `awk`, `tar`, `stat`, or `nproc`** on Linux or macOS:
     - **Separate build-time digests per concern (no broad proof invalidation):** in [`snek/build.rs`](/snek/build.rs), compute separate build-time SHA-256 digests (mirroring `SNEK_TRANSLATOR_DIGEST`) for each responsibility moved from bundled scripts into Rust:
       - `SNEK_SANDBOX_DIGEST` (step staging/execution code only) -> enters `Sealed::digest()` (`toolchain.sandbox`) ONLY, NOT `mir/sources.sha256` (matching `step.sh` today, so process-cleanup edits never churn `sources.sha256`).
       - `SNEK_PRINT_DIGEST` (MIR printing & `From`/`TryFrom` conversion extraction) -> enters `Print` step keys and `mir/sources.sha256` ONLY (NEVER `Sealed::digest()`, so printer edits never invalidate `theorem`/`typing`/`verdict` proofs across crates!).
       - `SNEK_INTERPRET_DIGEST` (interpretation logic) -> enters `Answers` step keys and `mir/sources.sha256` ONLY.
       - `SNEK_LINES_DIGEST` (line-mapping logic in `snek/src/lines.rs`) -> enters `Marks`/`Lines` step keys ONLY.
     - **Fixed relative path layout:** create a fresh per-step working directory `work` with fixed relative subdirectories (`proofs/`, `crates/<name>/`, `tests/`, `tmp/`, `home/`, `kept/`) plus fixed symlinks at relative names (`stdlib` -> shared read-only stdlib tree, `rattle` -> shared read-only checkout). Run every step with `.current_dir(&work)` and pass **only relative paths** (`stdlib/rattle`, `crates/<name>/...`, `proofs/...`, `rattle/rattle/library/...`) — never embed the random temp directory path or symlink target in command arguments, step cache keys, or outputs. Update [`snek/src/lines.rs`](/snek/src/lines.rs#L107-L108) to strip the canonical relative prefixes (`crates/<name>/`, `rattle/rattle/library/`) so line maps and `.rpkg` outputs remain byte-for-byte identical across hosts.
     - **Zero-copy shared toolchain + read-only staged step inputs:** copy ONLY each step's own small inputs (`crates/<name>/...`, `proofs/...`, `tests/...`) into `work` as **copied read-only files (`0o444`, read-only parent dirs)** — never hardlinks into `~/.cache/snek` or the repo checkout — so a step cannot mutate the shared store or working tree, and undeclared sibling files in the repo are absent from `work`. Reach the large immutable `stdlib` bundle (112 MB `rattle` + stdlib) and pinned `rattle` checkout through those fixed symlinks to one shared, hash-named, read-only tree (`0o444` files / `0o555` folders, `0o555` executables) in `~/.cache/rattle2/`, avoiding hundreds of GB of redundant copies across parallel steps.
     - **Cleared environment & cache-key completeness:** launch steps with `.env_clear()` and explicit minimal deterministic env (`HOME=home`, `TMPDIR=tmp`, `LANG=C.UTF-8`, `TERM=dumb`, `RATTLE_COMMIT=...`, plus `GLIBC_TUNABLES` on Linux). Remove `--untracked` from `rattle` invocations in [`snek/src/plan.rs`](/snek/src/plan.rs#L1799) (pass only explicit staged paths and fail loudly on any undeclared dependency read), and include `SNEK_SANDBOX_DIGEST` + staged layout in `Sealed::digest()`.
     - **Process-group teardown & stale cleanup:** spawn each child in its own process group (`setpgid`, plus `PR_SET_PDEATHSIG(SIGKILL)` on Linux and a `Drop`/signal guard sending `SIGKILL` to `-pgid` when `snek` or `snek_runner` exits or is cancelled) so interrupted proofs never leak orphan `rattle` processes; sweep stale `work.*` directories whose owner PID is gone at startup.
   - Because static-PIE `x86_64-linux` `rattle` runs with zero glibc dependency and real host `/proc/self/exe` works inside `systemd-nspawn` / `ProtectProc` containers without mounting procfs, `snek prove` runs on bare non-Nix Linux and inside hardened containers with zero Nix `rattle-root`.
2. **Migrate foreign image linking (`snek_runner`, `native_ffi`), `rattle/sandbox.sh` root lookup, Nix, and `scale.py`:**
   - Update [`snek/src/image.rs`](/snek/src/image.rs) (stripping relative `proofs/` paths), [`rattle/snek_runner/image.sh`](/rattle/snek_runner/image.sh), and [`rattle/native_ffi/image.sh`](/rattle/native_ffi/image.sh) so foreign-image C and offline vendored Cargo linking run directly in a fresh staged temp directory without invoking `rattle/sandbox.sh` (ensuring `snek prove snek_runner`, `snek prove native_ffi`, and PR #470's runner setup succeed inside `systemd-nspawn` containers, closing `#507` completely!). Keep [`rattle/native_cargo.sh`](/rattle/native_cargo.sh) under `rattle/sandbox.sh` intact for [`rattle/native_bench.sh`](/rattle/native_bench.sh) so `native_bench.sh`'s unproved Rattle binary (`RATTLE2_NATIVE_BENCH=/proofs/native_bench-unproved`) keeps working inside its sandbox.
   - Update [`rattle/snek_runner/src/seal.rt`](/rattle/snek_runner/src/seal.rt) (coordinating with [PR #470](https://github.com/kixel-ai/rattle2/pull/470) if already merged) to match `snek`'s bwrap-free staged runner digest/protocol, and re-prove `rattle/snek_runner`.
   - In [`rattle/sandbox.sh`](/rattle/sandbox.sh#L59-L73), resolve `rattle-root` via the same Nix `nix build --out-link` path it already uses for `rattle-bootstrap-root` instead of calling `snek toolchain --root` (so `rattle/sandbox.sh` stays completely self-contained for `--build` and third-party corpus callers even after `snek` drops `rattle-root`!).
   - Remove `SNEK_RATTLE_ROOT` and `rattle-root` wrapping from `packages.*.snek` in [`flake.nix`](/flake.nix), [`snek/src/toolchain.rs`](/snek/src/toolchain.rs), [`snek/build.rs`](/snek/build.rs), [`rattle/snek_runner/snek.toml`](/rattle/snek_runner/snek.toml) (also dropping `rattle/sandbox.sh` from `[foreign].sources`), [`rattle/native_ffi/snek.toml`](/rattle/native_ffi/snek.toml) (also dropping `rattle/native_cargo.sh` from `[foreign].sources`), and `quest.toml`'s `snek` path lists, while keeping [`nix/rattle-root.nix`](/nix/rattle-root.nix) intact for `rattle/sandbox.sh`.
   - Replace [`snek/scale.py`](/snek/scale.py)'s fake-`bwrap`-on-`PATH` interception with an explicit internal test stub hook so 500-crate scale measurements keep working without `bwrap`.
3. **Update docs, rules, and release workflow notes:**
   - Update [`AGENTS.md`](/AGENTS.md) and [`README.md`](/README.md) (lines 592, 5414, 5622, 5718) to state the exact trust boundary honestly: `snek` runs our pinned trusted `kixel-ai/rattle` compiler in fresh per-step read-only staged temp directories with a cleared environment (no `bwrap` or Nix `rattle-root`, preventing store mutation and catching accidental relative leaks, without OS mount-namespace enforcement against deliberate absolute host paths), while untrusted third-party corpora in `rattle/sandbox.sh` still run under networkless `bwrap`.
   - Update [`.github/workflows/release.yml`](/.github/workflows/release.yml) release notes (line 121) to drop `"needs Nix or SNEK_RATTLE_ROOT"`, and update [`snek/tests/standalone.sh`](/snek/tests/standalone.sh) to preserve the assertion that changing `SNEK_PRINT_DIGEST` (failing loudly if its marker is missing) leaves `doubled` `proven` and reruns ONLY `doubled.print`, while testing standalone `snek` with `bwrap` absent from `PATH` and `SNEK_RATTLE_ROOT` unset.
4. **Verification (proven vs tested):**
   - **Proven:** 64-bit Rattle MIR of `rattle/snek_runner` and any refreshed crates (`just mir --upload` if embedded runner/printer hashes change).
   - **Tested only:**
     - `snek` unit tests + negative test confirming an undeclared sibling file outside staged inputs is NOT visible to a step and fails rather than being cached.
     - Negative test confirming staged step inputs and shared read-only `stdlib`/`rattle` trees reject writes (`0o444`/`0o555`) and never alter the repo or cache.
     - Simulated container test (`systemd-nspawn` / read-only `/proc/sys`) proving BOTH a normal crate AND `rattle/snek_runner` (exercising foreign image linking!) succeed with zero `bwrap` and zero `SNEK_RATTLE_ROOT`.
     - Process-group cleanup test confirming interrupting a running step terminates its child processes and removes/sweeps its temp directory.
     - `just test-standalone`, `just test-runner`, `python3 snek/scale.py`, `rattle/sandbox.sh` third-party/build regression check (`rattle/test.sh`), and `nix develop --command quest gate just ci`.

## Closes

- [snek: bwrap --proc /proc fails with EPERM inside Linux CI containers (systemd-nspawn / ProtectKernelTunables)](https://github.com/kixel-ai/rattle2/issues/507)

## Related

- [Release snek-v0.1.1 with bwrap-free staged-tempdir runner](/quest/m9/release-snek-v0-1-1.md) - optional patch release if this lands ahead of multi-arch proving
- [Enable native `aarch64-linux` proving and `mir --upload` in `snek`](/quest/m19/snek-multi-arch-proving.md) - builds on this bwrap-free runner for zero-Nix ARM64 Linux proving
- [Enable native `aarch64-darwin` proving on macOS via `mir2llvm`](/quest/m19/macos-arm64-proving.md) - reuses this pure-Rust staged-tempdir runner on macOS without `sandbox-exec`, Nix, or GNU `bash`
- [Release `snek-v0.2.0` with bwrap-free ARM64 Linux proving](/quest/m19/release-snek-v0-2-0.md) - unblocks `moq-dev/kodecs#679` and `moq-dev/moq#14480`
- [Let the native runner decide by default](/quest/m12/snek-native-rattle.md) - [PR #470](https://github.com/kixel-ai/rattle2/pull/470) shares `snek_runner`'s `Sealed` digest

## Hosts

- linux - verifies bwrap-free proving, `snek_runner`, container simulation, and `just ci`
- x86_64 - proves `rattle/snek_runner` and refreshes `mir/` attestations until `aarch64-linux` proving lands
