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
  - **Proven:** 64-bit Rattle MIR of `core..std` and every proved `snek` crate (checked by AnTT identically to Linux).
  - **Tested only:**
    1. **Self-hosting loop on `mini`:** export `compiler/cli/rattle` MIR + `antt.shims` using the macOS `rattle` binary, recompile via `mir2llvm`, and verify identical MIR output.
    2. **Cross-OS/arch byte-parity:** verify `snek prove --check` produces byte-identical `.rpkg` JSON, `cases.txt`, `lines`, and `mir/sources.sha256` across `aarch64-darwin` (`mini`), `aarch64-linux` (`azure-arm`), and `x86_64-linux` (`azure-x64`).
    3. Verify standalone `snek` proves a sample crate on `mini` outside `nix develop` with zero Nix, zero `bwrap`, and zero `opt`/`llc` on `PATH`, and run full `just ci` on `mini` (verifying `[tests.prove]` actually proves) and `azure-arm`.

## Related

- [Release `snek-v0.3.0` with macOS proving and universal LLVM backend fallback](/quest/m19/release-snek-v0-3-0.md)
- Adopted `kixel-ai/rattle`'s `sha256_*` stdlib bump for `rattle/sha256`, rebuilding every platform pinned in `snek.toml` when bumping `rattle.commit`.

## Hosts

- macos - builds macOS `rattle` + `stdlib`, verifies self-hosting and zero-Nix proving on `mini`
- aarch64
- linux - cross-checks byte-for-byte MIR and `sources.sha256` parity against Linux

## Related

- **Decisions** Maintainer approved updating the host references in `AGENTS.md` and `.agents/skills/{rattle,antt}/SKILL.md` to include ARM64 macOS, then re-reviewing and merging this PR. See [maintainer decision](https://github.com/kixel-ai/snek/pull/587#issuecomment-8162950746).
- **Validation** The pinned `02de178b9799f273b1f11f84d6f565fd8d326263` Rattle compiler proves the stored MIR manifests, including all 84 manifests retained from `origin/main`. The translator and every translated function remain covered by the repository's differential interpreter checks. The Darwin compiler, stdlib bundle, native hosted execution, and all translation outputs are tested only. On implementation head `59270f64e`, `snek prove --check` passed on `azure-arm` and `mini` (2,947 steps on `mini`). `nix develop --command quest gate just ci` passed on `azure-arm` with all 32 checks. On `mini`, the parallel gate completed 31 checks and its `snek-ffi-c` check hit a Nix daemon/SQLite contention failure; the same check passed when run in isolation, so all 32 checks passed on both hosts. On `mini`, the native self-host export command `nix develop --command quest gate rattle/packages.sh .tmp/selfhost-packages` completed with `antt.shims` SHA-256 `76df0453892dd62eb9e6a73e65508c536a7666a4ed3854fa63ef16d51850629b` and the hosted package set, then `nix develop --command quest gate rattle/bootstrap-arm64.sh .tmp/selfhost-packages .tmp/selfhost-rattle` rebuilt the compiler with SHA-256 `80a60f9ae51385bf2d45d3fa8ab3a70b78a62fa8925b1f94349402495f3eaa5`. This native self-host/export loop is tested only. The final documentation update is pushed on the branch head reported with this validation.
