# [M] Enable native aarch64-darwin proving on macOS via mir2llvm

## Goal

Build native `aarch64-apple-darwin` executables for full `compiler/cli/rattle` (209 crates via `mir2llvm` + `libantt_static.a` with Mach-O `LC_UUID`), `mirtext`, `interpret`, and `lines` on `mini`, produce and upload the pre-compiled `aarch64-darwin` `stdlib-<sha>.tar.zst` bundle to `https://mir.moq.dev`, pin it in [`snek.toml`](/snek.toml), and enable native `snek prove` / `check` / `mir --upload` / `just ci` on Apple Silicon Macs with zero Nix and zero `bwrap` — verified by self-hosting and byte-for-byte MIR parity against Linux.

Non-goals: `x86_64-darwin` proving, Windows proving, or macOS `sandbox-exec` Seatbelt isolation (replaced by staged per-step temp directories + cleared env per [`/quest/m9/snek-drop-bwrap-sandbox.md`](/quest/m9/snek-drop-bwrap-sandbox.md)).

## Plan

Decided 2026-12-26 (maintainer, `/quest-plan`):
- ✅ Native `aarch64-apple-darwin` `rattle` compiled via `mir2llvm` + `libantt_static.a` (with `LC_UUID` cache keying from [`kixel-ai/rattle#7`](https://github.com/kixel-ai/rattle/issues/7)) running inside `snek`'s bwrap-free staged-tempdir runner with zero Nix requirement (rejected: Linux VM on macOS; `sandbox-exec` Seatbelt profiles).

Implementation steps:

- **macOS ARM64 compiler & `stdlib` build pipeline (reusing `rattle/bootstrap-arm64.sh` / unified `mir2llvm` builder):**
  - Build `libantt_static.a` for `aarch64-apple-darwin` via `kixel-ai/rattle`'s `rattle/bootstrap/build-static.sh` (using stable `rustc` on `mini` and Mach-O `LC_UUID` from [`kixel-ai/rattle#7`](https://github.com/kixel-ai/rattle/issues/7)).
  - Compile the 209-crate `compiler/cli/rattle` MIR via `mir2llvm` parallel CGUs + Darwin `hosted.c` (`mir2llvm-darwin-hosted-runtime.md`), link with Apple `ld` / `lld` (preserving automatic `LC_UUID`), and build `mirtext`, `interpret`, and `lines` via the same path.
  - Run `rattle/stdlib.sh` natively on `mini` to check `checked_logic` + `checked_linux_logic` and prove `core..std`, producing a deterministic `aarch64-darwin` `stdlib-<sha>.tar.zst` bundle, and upload it to `https://mir.moq.dev`.
- **Wire `aarch64-darwin` into [`snek`](/snek) and [`snek.toml`](/snek.toml):**
  - Add the `aarch64-darwin` `(compiler, stdlib)` SHA-256 entry to `[rattle]` in [`snek.toml`](/snek.toml) and refresh committed `mir/sources.sha256` (which lists all pinned `(arch-os, compiler, stdlib)` entries sorted so `x86_64-linux`, `aarch64-linux`, and `aarch64-darwin` emit byte-identical `sources.sha256`).
  - Update `can_prove()` in [`snek/src/main.rs`](/snek/src/main.rs) to enable `aarch64-darwin` alongside `x86_64-linux` and `aarch64-linux`.
- **Verification (proven vs tested):**
  - **Proven:** 64-bit Rattle MIR of `core..std` and every proved `rattle2` crate (checked by AnTT identically to Linux).
  - **Tested only:**
    1. **Self-hosting loop on `mini`:** export `compiler/cli/rattle` MIR + `antt.shims` using the macOS `rattle` binary, recompile via `mir2llvm`, and verify identical MIR output.
    2. **Cross-OS/arch byte-parity:** verify `snek prove --check` produces byte-identical `.rpkg` JSON, `cases.txt`, `lines`, and `mir/sources.sha256` across `aarch64-darwin` (`mini`), `aarch64-linux` (`azure-arm`), and `x86_64-linux` (`azure-x64`).
    3. Verify standalone `snek` proves a sample crate on `mini` outside `nix develop` with zero Nix installed/referenced, and run full `just ci` on `mini` and `azure-arm`.

## Required

- [Add Darwin (macOS) hosted runtime support to `mir2llvm`](/quest/m19/mir2llvm-darwin-hosted-runtime.md)
- [Enable native `aarch64-linux` proving in `snek` and Nix](/quest/m19/snek-multi-arch-proving.md)
- [Drop `bwrap` sandboxing and Nix `rattle-root` in favor of staged per-step temp directories](/quest/m9/snek-drop-bwrap-sandbox.md)

## Waiting

- kixel-ai/rattle: [kixel-ai/rattle#7](https://github.com/kixel-ai/rattle/issues/7) (Mach-O `LC_UUID` build-id in `antt-elab` and `aarch64-apple-darwin` in `bootstrap/build-static.sh`) merged on `kixel-ai/rattle` `main` (verify via `gh issue view 7 -R kixel-ai/rattle`)

## Related

- [Use `mir2llvm` as universal non-x86-64 hosted executable backend in `snek`](/quest/m19/snek-llvm-hosted-fallback.md)
- [Release `snek-v0.3.0` with macOS proving and universal LLVM backend fallback](/quest/m19/release-snek-v0-3-0.md)

## Hosts

- macos - builds macOS `rattle` + `stdlib`, verifies self-hosting and zero-Nix proving on `mini`
- aarch64
- linux - cross-checks byte-for-byte MIR and `sources.sha256` parity against Linux
