# [M] Enable native aarch64-linux proving and mir --upload in snek

## Goal

Promote `aarch64-linux` (`azure-arm`) to a full peer proving host alongside `x86_64-linux` across `snek`, `snek.toml`, `flake.nix`, `quest.toml`, and `.github/workflows/release.yml`: `just toolchain`, `just check`, `just prove`, `just mir --upload`, `just lines`, and `just ci` all prove natively on `aarch64-linux` (with zero `bwrap` or Nix `rattle-root` via the bwrap-free staged runner and automatic `mir2llvm` crate binary execution via [`/quest/m19/snek-llvm-hosted-fallback.md`](/quest/m19/snek-llvm-hosted-fallback.md)) and produce identical committed `rpkg.sha256` / `sources.sha256` hashes to `x86_64-linux`.

Non-goals: executing native x86-64 ELFs (`native_relay`, `native_ffi`, `asm fn`) on ARM64 (those stay gated to `x86_64-linux`), cutting the `snek-v0.2.0` GitHub Release tag (owned by [`/quest/m19/release-snek-v0-2-0.md`](/quest/m19/release-snek-v0-2-0.md)), or macOS proving (owned by [`/quest/m19/macos-arm64-proving.md`](/quest/m19/macos-arm64-proving.md)).

## Plan

Decided 2026-12-26 (maintainer): ✅ commit `rattle.commit` plus the sorted `(arch, compiler_sha256, stdlib_sha256)` entries from `snek.toml` into `sources.sha256` (preserving exact binary attestation for every pinned architecture while producing byte-identical `sources.sha256` on both `x86_64-linux` and `aarch64-linux`; rejected: omitting compiler binary hashes from `sources.sha256`; rejected: keeping separate per-architecture `sources.sha256` files).

- **Multi-arch `[rattle]` pins in [`snek.toml`](/snek.toml) and [`snek/src/manifest.rs`](/snek/src/manifest.rs):**
  - Point `SOURCE` in [`snek/src/toolchain.rs`](/snek/src/toolchain.rs) at `https://github.com/kixel-ai/rattle`, add per-arch `compiler` + `stdlib` SHA-256 entries for `x86_64-linux` and `aarch64-linux` in `snek.toml`, and build + upload the portable `aarch64-linux` `stdlib-<sha>.tar.zst` bundle to `https://mir.moq.dev`.
  - **Portable zero-Nix `aarch64-linux` bundle (with hash-attested prebuilt helpers):** link the uploaded `aarch64-linux` `rattle`, `mirtext`, `interpret`, and `lines` binaries statically with `aarch64-unknown-linux-musl` (using `kixel-ai/rattle#4`'s verified musl `build-static.sh` path, zero `/nix/store` RPATH!) and package `mirtext`, `interpret`, and `lines` beside `rattle` in `stdlib-<sha>.tar.zst` together with a `helpers.sha256` manifest recording each helper's exact source hash (per [`/quest/m19/snek-llvm-hosted-fallback.md`](/quest/m19/snek-llvm-hosted-fallback.md), `snek` uses a prebuilt helper only when its source hash matches current repo/bundled sources, and otherwise rebuilds via `mir2llvm` or refuses loudly — keeping `rattle/mirtext/src/*.rt` and `rattle/interpret/src/*.rt` attested in step keys and `sources.sha256` while letting standalone non-Nix ARM64 users prove with zero local LLVM tools!).
  - **Cross-arch `sources.sha256` attestation ([`snek/src/repo.rs`](/snek/src/repo.rs#L705-L707)):** replace the single-host `rattle.compiler` / `rattle.stdlib.sha256` lines in `sources.sha256` with `rattle.commit` plus the sorted `(arch, compiler_sha256, stdlib_sha256)` entries from `snek.toml` so `just mir --upload` on `azure-arm` and `azure-x64` produce **byte-identical** `mir/sources.sha256` and `mir/rpkg.sha256`, while `snek toolchain` and the local proof ledger/cache verify and key on the running host's exact `compiler` + `stdlib` SHA-256.
- **Enable `aarch64-linux` across `snek`, `quest.toml`, `standalone.sh`, and `release.yml`:**
  - In [`snek/src/main.rs`](/snek/src/main.rs#L1201), update `can_prove()` from `x86_64` Linux only to `x86_64` or `aarch64` Linux, and add a `--can-prove` flag to `snek toolchain` (exit 0 when `can_prove()` is true, exit 1 otherwise; needs no repository or download, replacing the removed `--root` flag) so scripts ask `snek` instead of hardcoding `uname` checks.
  - Update [`quest.toml`](/quest.toml#L147) (`[tests.prove]`) and [`snek/tests/standalone.sh`](/snek/tests/standalone.sh) to check `snek toolchain --can-prove` instead of hardcoding `Linux x86_64`, so `just ci` on `azure-arm` runs `snek prove --check` and standalone proving with zero Nix, zero `bwrap`, and zero local LLVM tools, while keeping `SNEK_STANDALONE_PROVE=0` (from [`/quest/m9/snek-staged-runner-hardening.md`](/quest/m9/snek-staged-runner-hardening.md)) in [`.github/workflows/release.yml`](/.github/workflows/release.yml) so 16 GB GitHub Actions release runners test standalone extraction and translation without from-scratch Rattle proofs.
  - Update [`.github/workflows/release.yml`](/.github/workflows/release.yml) release notes (line 121) to advertise bwrap-free zero-Nix proving on both `x86_64-linux` and `aarch64-linux`, ready for [`/quest/m19/release-snek-v0-2-0.md`](/quest/m19/release-snek-v0-2-0.md).
  - Ensure [`flake.nix`](/flake.nix) exposes `packages.aarch64-linux.snek` cleanly alongside `packages.x86_64-linux.snek` (with no `rattle-root` wrapper needed).
- **Native-x86 execution spikes & `snek_runner`:**
  - Keep `native_relay`, `native_ffi`, and `asm fn` execution steps gated to `x86_64-linux` (their MIR proofs still run on `aarch64-linux`; only running the emitted x86-64 ELF requires `x86_64-linux`).
  - The [hosted backend](/quest/m19/snek-llvm-hosted-fallback.md) owns running `snek_runner` on `aarch64-linux`. Keep Rust `snek` deciding on ARM64 until that support lands.
- **Verification (proven vs tested):**
  - **Proven:** 64-bit MIR of every proved crate (verified by AnTT on both `azure-arm` and `azure-x64`).
  - **Tested only:** run full `just ci` on BOTH `azure-arm` and `azure-x64` (confirming `[tests.prove]` actually proves on `azure-arm`), verify `snek prove --check` and `just mir --upload` agree byte-for-byte on committed `mir/sources.sha256` / `mir/rpkg.sha256` across both hosts, and test `snek/tests/standalone.sh` on `aarch64-linux` with no `bwrap` and no Nix `rattle-root`.

## Required

- [Use `mir2llvm` as universal non-x86-64 hosted executable backend in `snek`](/quest/m19/snek-llvm-hosted-fallback.md)
## Related

- [Release `snek-v0.2.0` with bwrap-free ARM64 Linux proving](/quest/m19/release-snek-v0-2-0.md) - publishes `snek-v0.2.0` once this and `snek-staged-runner-hardening.md` land, unblocking `moq-dev/kodecs#679` and `moq-dev/moq#14480`
- [Rename `kixel-ai/rattle2` to `kixel-ai/snek` after `release-snek-v0-2-0` and first graduations](/quest/m19/rename-rattle2-to-snek.md) - deferred past `snek-v0.2.0` and the first two graduations
- [Enable native `aarch64-darwin` proving on macOS via `mir2llvm`](/quest/m19/macos-arm64-proving.md) - extends multi-arch proving to macOS
- [Let the native runner decide by default](https://github.com/kixel-ai/rattle2/pull/470) - benefits from `aarch64-linux` `snek_runner` and faster ARM64 proving
- [`kixel-ai/dotfiles#1750`](https://github.com/kixel-ai/dotfiles/issues/1750) - follow-up to place `kixel-ai/rattle2` primarily on `azure-arm` in `fleet.toml` and `HOSTS.md` once this lands

## Hosts

- linux
- aarch64 - validates native ARM64 proving, `standalone.sh`, and `just ci`
- x86_64 - validates cross-arch `sources.sha256` / `rpkg.sha256` parity and `just ci`
