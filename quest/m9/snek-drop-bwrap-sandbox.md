# [M] Drop bwrap sandboxing and Nix rattle-root in favor of staged per-step temp directories

## Goal

Replace `bwrap` and Nix `rattle-root` across [`snek/src/sandbox.rs`](/snek/src/sandbox.rs), [`rattle/snek_runner/src/seal.rt`](/rattle/snek_runner/src/seal.rt), [`rattle/sandbox.sh`](/rattle/sandbox.sh), and [`flake.nix`](/flake.nix) with fresh per-step staged temporary directories and a cleared environment (`env_clear()`), so `snek prove`, `check`, `test`, and `bench` run natively inside Linux containers (`systemd-nspawn` / `ProtectProc`), on non-Nix Linux hosts (`x86_64` and `aarch64`), and on macOS (`aarch64-darwin`) with zero `bwrap`, zero `/proc` mount errors, and zero Nix `rattle-root` dependency.

Non-goals: cutting a `snek` release (tracked in [`/quest/m9/release-snek-v0-1-1.md`](/quest/m9/release-snek-v0-1-1.md) and [`/quest/m19/release-snek-v0-2-0.md`](/quest/m19/release-snek-v0-2-0.md)), adding `aarch64-linux` or `aarch64-darwin` compiler bundles (owned by [`/quest/m19/snek-multi-arch-proving.md`](/quest/m19/snek-multi-arch-proving.md) and [`/quest/m19/macos-arm64-proving.md`](/quest/m19/macos-arm64-proving.md)), or untrusted-code OS isolation (we pin and trust our `kixel-ai/rattle` commit).

## Plan

Decided 2026-12-26 (maintainer, `/quest-plan`):
- ✅ Drop `bwrap` sandboxing and Nix `rattle-root` everywhere in favor of staged per-step temp directories + cleared environment (`env_clear()`), retiring the `bwrap` synthetic-`/proc` workaround (`m9/snek-container-proc.md`) and removing the Nix `rattle-root` requirement for non-Nix Linux and macOS hosts (rejected: keeping Linux `bwrap` with synthetic `/proc` and staging only on macOS; adding macOS `sandbox-exec` Seatbelt profiles).

Implementation steps:

1. **Direct staged-tempdir runner in [`snek/src/sandbox.rs`](/snek/src/sandbox.rs):**
   - Replace `bwrap`, `find_libraries` (`ld.so.cache`), `nix/rattle-root.nix` lookup, and `step.sh` pipe framing with a direct cross-platform Rust step runner:
     - Create a fresh per-step temp directory (`work`) containing clean `home/`, `tmp/`, `proofs/`, and staged read-only views (hardlinks/copies/symlinks) of ONLY the step's declared inputs (plus `/stdlib` and pinned checkout paths passed explicitly via command args).
     - Launch the command directly via `Command::new(...)` with `.env_clear()`, explicit minimal deterministic env (`HOME`, `TMPDIR`, `LANG=C.UTF-8`, `TERM=dumb`, `GLIBC_TUNABLES` on Linux, `RATTLE_COMMIT`), stdin null, and `.current_dir(...)`.
     - Collect declared output files and optional kept AnTT cache directory directly from `work`, then clean up `work`.
     - Replace `Sealed::digest()`'s `bwrap` flag list with a canonical platform-independent step-isolation marker + staged layout digest so bare metal, Linux containers, non-Nix hosts, and macOS compute clean, deterministic cache keys (and real host `/proc/self/exe` works natively in `systemd-nspawn` / `ProtectProc` containers with zero `EPERM`).
2. **Update [`rattle/snek_runner`](/rattle/snek_runner) and [`rattle/sandbox.sh`](/rattle/sandbox.sh):**
   - Update [`rattle/snek_runner/src/seal.rt`](/rattle/snek_runner/src/seal.rt) (and coordinate with [PR #470](https://github.com/kixel-ai/rattle2/pull/470) if already merged) to match `snek`'s bwrap-free staged runner digest/protocol, and re-prove `rattle/snek_runner`.
   - Simplify [`rattle/sandbox.sh`](/rattle/sandbox.sh) (used by `rattle/stdlib.sh`, `rattle/test.sh`, and `rattle/bootstrap*.sh`) to run in a clean staged temp directory with a cleared environment instead of invoking `bwrap` + `rattle-root`, and remove `SNEK_RATTLE_ROOT` / `rattle-root` wiring from [`flake.nix`](/flake.nix), [`nix/rattle-root.nix`](/nix/rattle-root.nix), and [`snek/src/toolchain.rs`](/snek/src/toolchain.rs) (keeping `rattle-bootstrap-root` only if still needed by `rattle/bootstrap.sh`).
   - Confirm static-PIE `x86_64-linux` `rattle` runs directly without Nix `rattle-root` on bare non-Nix Linux and inside containers.
3. **Update docs and rules:**
   - Update [`AGENTS.md`](/AGENTS.md) to reflect that proof steps run in fresh per-step staged temporary directories with a cleared environment (no `bwrap` or Nix `rattle-root`) against our pinned trusted `kixel-ai/rattle` commit.
   - Update [`snek/tests/standalone.sh`](/snek/tests/standalone.sh) and [`rattle/test.sh`](/rattle/test.sh) to verify bwrap-free execution (including inside a restricted container / with `bwrap` absent from `PATH` and `SNEK_RATTLE_ROOT` unset).
4. **Verification (proven vs tested):**
   - **Proven:** 64-bit Rattle MIR of `rattle/snek_runner` and any refreshed crates (`just mir --upload` if `print.sh`/`step.sh` hashes change).
   - **Tested only:** `snek` unit tests, `rattle/test.sh`, `just test-standalone` (with no `bwrap` and no `SNEK_RATTLE_ROOT`), simulated container execution (`systemd-nspawn`-like read-only `/proc/sys`), `just test-runner`, and `nix develop --command quest gate just ci`.

## Closes

- [snek: bwrap --proc /proc fails with EPERM inside Linux CI containers (systemd-nspawn / ProtectKernelTunables)](https://github.com/kixel-ai/rattle2/issues/507)

## Related

- [Release snek-v0.1.1 with bwrap-free sandbox](/quest/m9/release-snek-v0-1-1.md) - optional patch release if this lands ahead of multi-arch proving
- [Enable native `aarch64-linux` proving in `snek` and Nix](/quest/m19/snek-multi-arch-proving.md) - builds on this bwrap-free runner for zero-Nix ARM64 Linux proving
- [Enable native `aarch64-darwin` proving on macOS](/quest/m19/macos-arm64-proving.md) - reuses this staged-tempdir runner on macOS without `sandbox-exec` or Nix
- [Release `snek-v0.2.0` with bwrap-free ARM64 proving](/quest/m19/release-snek-v0-2-0.md) - unblocks `moq-dev/kodecs#679` and `moq-dev/moq#14480`
- [Let the native runner decide by default](/quest/m12/snek-native-rattle.md) - [PR #470](https://github.com/kixel-ai/rattle2/pull/470) shares `snek_runner`'s `Sealed` digest

## Hosts

- linux - verifies bwrap-free proving, `snek_runner`, container simulation, and `just ci`
- x86_64 - proves `rattle/snek_runner` and refreshes `mir/` attestations until `aarch64-linux` proving lands
