# [M] Enable native aarch64-darwin proving on macOS via mir2llvm

## Goal

Build native `aarch64-apple-darwin` executables for full `compiler/cli/rattle` (209 crates via `mir2llvm` + `libantt_static.a` with Mach-O `LC_UUID`), `mirtext`, `interpret`, and `lines` on `mini`, produce and upload the pre-compiled `aarch64-darwin` `stdlib-<sha>.tar.zst` bundle (including prebuilt `mirtext`, `interpret`, and `lines`) to `https://mir.moq.dev`, pin it in [`snek.toml`](/snek.toml), update [`.github/workflows/release.yml`](/.github/workflows/release.yml) release notes, and enable native `snek prove` / `check` / `mir --upload` / `just ci` on Apple Silicon Macs with zero Nix, zero `bwrap`, and zero local LLVM tools needed for proving — verified by self-hosting and byte-for-byte MIR parity against Linux.

Non-goals: `x86_64-darwin` proving, Windows proving, macOS `sandbox-exec` Seatbelt isolation (replaced by staged per-step temp directories + cleared env per the bwrap-free staged runner), or cutting the `snek-v0.3.0` GitHub Release tag (owned by [`/quest/m19/release-snek-v0-3-0.md`](/quest/m19/release-snek-v0-3-0.md)).

## Plan

Decided 2026-12-26 (maintainer, `/quest-plan`):
- ✅ Native `aarch64-apple-darwin` `rattle` compiled via `mir2llvm` + `libantt_static.a` (with `LC_UUID` cache keying from [`kixel-ai/rattle#7`](https://github.com/kixel-ai/rattle/issues/7)) running inside `snek`'s bwrap-free pure-Rust staged-tempdir runner with zero Nix requirement (rejected: Linux VM on macOS; `sandbox-exec` Seatbelt profiles).

Implementation steps:

- **macOS ARM64 compiler & `stdlib` build pipeline (reusing `rattle/bootstrap-arm64.sh` / unified `mir2llvm` builder):**
  - Build `libantt_static.a` for `aarch64-apple-darwin` via `kixel-ai/rattle`'s `rattle/bootstrap/build-static.sh` (using stable `rustc` on `mini` and Mach-O `LC_UUID` from [`kixel-ai/rattle#7`](https://github.com/kixel-ai/rattle/issues/7)).
  - Compile the 209-crate `compiler/cli/rattle` MIR via [`mir2llvm/examples/hosted.rs`](/mir2llvm/examples/hosted.rs) and the Darwin hosted runtime, then link it with Apple `ld` / `lld`; compile and link `mirtext`, `interpret`, and `lines` through the same hosted path.
  - Add a macOS staged (non-`bwrap`) execution path to [`rattle/stdlib.sh`](/rattle/stdlib.sh) and accept a configurable/relative `STDLIB` path in [`rattle/steps.py`](/rattle/steps.py) (defaulting to `/stdlib` under Linux `bwrap` so Linux `stdlib.sh` stays intact) so `rattle/stdlib.sh` runs natively on `mini` without trying to write to `/stdlib`. Check `checked_logic` + `checked_linux_logic` and prove `core..std`, package `rattle`, `mirtext`, `interpret`, `lines`, and `helpers.sha256` (matching [the ARM64 Linux bundle](/docs/proving.md#the-arm64-bundle)) inside the deterministic `aarch64-darwin` `stdlib-<sha>.tar.zst` bundle, and upload it to `https://mir.moq.dev`.
- **Wire `aarch64-darwin` into [`snek`](/snek), [`snek.toml`](/snek.toml), [`quest.toml`](/quest.toml), and [`.github/workflows/release.yml`](/.github/workflows/release.yml):**
  - Add the `aarch64-darwin` `(compiler, stdlib)` SHA-256 entry to `[rattle]` in [`snek.toml`](/snek.toml) (matching the current `rattle.commit`) and refresh committed `mir/sources.sha256` (which lists all pinned `(arch-os, compiler, stdlib)` entries sorted so `x86_64-linux`, `aarch64-linux`, and `aarch64-darwin` emit byte-identical `sources.sha256`).
  - Update `can_prove()` in [`snek/src/main.rs`](/snek/src/main.rs#L1201) to enable `aarch64-darwin` alongside `x86_64-linux` and `aarch64-linux`.
  - Verify [`quest.toml`](/quest.toml#L147) (`[tests.prove]`) and [`snek/tests/standalone.sh`](/snek/tests/standalone.sh) check `snek toolchain --can-prove` (wired in [#561](https://github.com/kixel-ai/rattle2/pull/561)) so `just ci` on `mini` genuinely executes `snek prove --check` instead of falling back to `snek fetch`.
  - Update [`.github/workflows/release.yml`](/.github/workflows/release.yml) release notes to advertise native proving on `x86_64-linux`, `aarch64-linux`, and `aarch64-darwin` with zero Nix/bwrap and automatic `mir2llvm` hosted execution on non-x86-64 hosts, ready for [`/quest/m19/release-snek-v0-3-0.md`](/quest/m19/release-snek-v0-3-0.md) to trigger the `0.3.0` cut right after merge.
- **Verification (proven vs tested):**
  - **Proven:** 64-bit Rattle MIR of `core..std` and every proved `rattle2` crate (checked by AnTT identically to Linux).
  - **Tested only:**
    1. **Self-hosting loop on `mini`:** export `compiler/cli/rattle` MIR + `antt.shims` using the macOS `rattle` binary, recompile via `mir2llvm`, and verify identical MIR output.
    2. **Cross-OS/arch byte-parity:** verify `snek prove --check` produces byte-identical `.rpkg` JSON, `cases.txt`, `lines`, and `mir/sources.sha256` across `aarch64-darwin` (`mini`), `aarch64-linux` (`azure-arm`), and `x86_64-linux` (`azure-x64`).
    3. Verify standalone `snek` proves a sample crate on `mini` outside `nix develop` with zero Nix, zero `bwrap`, and zero `opt`/`llc` on `PATH`, and run full `just ci` on `mini` (verifying `[tests.prove]` actually proves) and `azure-arm`.

## Related

- [Release `snek-v0.3.0` with macOS proving and universal LLVM backend fallback](/quest/m19/release-snek-v0-3-0.md)
- [Adopt `kixel-ai/rattle` `sha256_*` stdlib bump for `rattle/sha256`](/quest/m19/adopt-wave1-fork-stdlib.md) - rebuilds every platform pinned in `snek.toml` when bumping `rattle.commit`

## Hosts

- macos - builds macOS `rattle` + `stdlib`, verifies self-hosting and zero-Nix proving on `mini`
- aarch64
- linux - cross-checks byte-for-byte MIR and `sources.sha256` parity against Linux

## Validation

- Built the native `aarch64-darwin` compiler and helper bundle. The compiler digest is `f7acf0052a696dcfcc8e7755cbcff4a3afcb01a8f44cb4c2e2a7a7a96187341c`, the bundle digest is `7b5c5440af648db38b748edbdeb99500246f3451dc3f21fa45deac242f1f5755`, and the public object downloaded byte-identically.
- `snek upload --check`, `snek toolchain --can-prove`, `cargo fmt --check`, shell syntax checks, and Python compilation passed.
- ARM64 Linux `snek prove --check` ran 238 steps and reused 2,776. x86-64 Linux ran with `SNEK_RUNNER=rust` and reused 3,114 steps. The committed `sources.sha256`, `rpkg.sha256`, `lines.sha256`, and `cases.txt` files matched byte-for-byte across Darwin, ARM64 Linux, and x86-64 Linux.
- The gated standalone check passed on `mini`, including the staged sandbox-digest and printer-digest mutations. Darwin re-signs each mutated Mach-O copy ad hoc so macOS can execute the test binary. The check ran outside Nix with no `bwrap`, `clang`, `opt`, or `llc` available on `PATH`.
- The interrupted local `just ci` process had exited without a captured result. It remains to be rerun under `quest gate`.

Rattle proves the pinned 64-bit MIR and its AnTT obligations. The translator, hosted LLVM lowering and linking, interpreter parity, self-hosting loop, cross-host byte parity, staged macOS execution, and standalone no-Nix/no-bwrap/no-LLVM checks are tests of this repository's translation and tooling.

## Models

Size: M
