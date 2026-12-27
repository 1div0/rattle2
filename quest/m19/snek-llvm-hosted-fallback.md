# [M] Use mir2llvm as universal non-x86-64 hosted executable backend in snek

## Goal

Add a unified hosted `mir2llvm` executable builder in [`snek`](/snek) so `snek` transparently compiles and runs Rattle executables (`mirtext`, `interpret`, `lines`, `snek_runner`, `snek bench`, and user hosted Rattle programs) natively on any supported non-x86-64 host/OS (`aarch64-linux`, `aarch64-darwin`, and any other 64-bit little-endian Linux) while keeping Rattle's verified native x86-64 backend as the default on `x86_64-linux` (with an optional `--backend llvm` override).

Non-goals: proving `mir2llvm` or the hosted C runtime, replacing Rattle's verified native x86-64 backend as default on `x86_64-linux`, executing `asm fn` x86-64 assembly blocks on non-x86-64 CPUs (those still refuse loudly), or Windows hosted executables.

## Plan

Decided 2026-12-26 (maintainer, `/quest-plan`):
- ✅ Build one unified `mir2llvm` hosted executable builder in `snek` covering ALL non-x86-64 executables (`mirtext`, `interpret`, `lines`, `snek_runner`, `snek bench`, and user hosted binaries), rather than limiting `mir2llvm` fallback to internal proving helpers only (rejected: leaving `snek bench` and user binaries x86-64-only).

Implementation steps:

- **Shared `snek` hosted executable builder (`snek/src/hosted_llvm.rs` or `snek/src/build.rs`):**
  - Given a Rattle binary crate (already proved or `--unproved` via `rattle` MIR export / `rattle/hosted`), lower via `rattle_ir::pkg::hosted` + `rattle_lower::mono::lower` -> `mir2llvm::hosted` + `translate_units` + `units::objects`, compile `mir2llvm/src/runtime.c` + `hosted.c` for the host triple, and link a native host executable (caching by content hash in `~/.cache/snek`).
  - Select the backend by host architecture/OS:
    - `x86_64-linux`: default to Rattle's verified native x86-64 backend (allow `--backend llvm` to opt into `mir2llvm` for differential cross-checking).
    - Non-x86-64 hosts with `mir2llvm` hosted support (`aarch64-linux`, other 64-bit LE Linux, and `aarch64-darwin` once [`/quest/m19/mir2llvm-darwin-hosted-runtime.md`](/quest/m19/mir2llvm-darwin-hosted-runtime.md) lands): automatically build and run executables via `mir2llvm` hosted mode.
    - Unsupported targets or crates containing native `asm fn` / unsupported syscalls: refuse loudly naming the construct (never silently skip or emit possibly wrong code).
- **Wire every `snek` binary-building path onto the unified builder:**
  - Proving helpers (`mirtext`, `interpret`, `lines`): replace ad-hoc ARM64-only helper shell scripts from [`/quest/m19/arm64-rattle-build-and-parity.md`](/quest/m19/arm64-rattle-build-and-parity.md) with the unified builder inside `snek`.
  - `snek_runner` ([`/quest/m12/snek-native-rattle.md`](/quest/m12/snek-native-rattle.md)): allow `snek_runner` to build and run via `mir2llvm` on `aarch64-linux` (and macOS once Darwin hosted runtime lands) instead of staying x86-64-only.
  - `snek bench` and hosted `snek` program execution (`snek/src/bench.rs`, `snek/src/main.rs`): support building and executing benchmark/program targets via `mir2llvm` on non-x86-64 hosts (clearly labeling output as `tested (mir2llvm)` rather than `verified x86-64 ELF`).
- **Verification (proven vs tested):**
  - **Proven:** nothing new (Rattle proves MIR only; `mir2llvm` + hosted C runtime are tested).
  - **Tested only:** on `azure-arm` (`aarch64-linux`), verify `mirtext`, `interpret`, `lines`, `snek_runner` (if landed), `snek bench --wall`, and a sample hosted Rattle program build and match x86-64 native output differentially; on `azure-x64` (`x86_64-linux`), verify default native x86-64 backend behavior is unchanged and `--backend llvm` matches native output; run `just ci` on both hosts.

## Required

- [Enable native `aarch64-linux` proving in `snek` and Nix](/quest/m19/snek-multi-arch-proving.md)

## Related

- [Add Darwin (macOS) hosted runtime support to `mir2llvm`](/quest/m19/mir2llvm-darwin-hosted-runtime.md) - extends this builder to `aarch64-darwin`
- [Enable native `aarch64-darwin` proving on macOS](/quest/m19/macos-arm64-proving.md) - consumes this builder for macOS helpers
- [Let the native runner decide by default](/quest/m12/snek-native-rattle.md) - enables `snek_runner` on non-x86-64 once both land
- [Release `snek-v0.3.0` with macOS proving and universal LLVM backend fallback](/quest/m19/release-snek-v0-3-0.md) - ships this in pre-compiled `snek` releases

## Hosts

- linux
- aarch64 - exercises non-x86-64 automatic `mir2llvm` hosted execution natively
- x86_64 - verifies default native x86-64 backend and `--backend llvm` differential parity
