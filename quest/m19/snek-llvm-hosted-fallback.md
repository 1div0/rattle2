# [M] Use mir2llvm as universal non-x86-64 hosted executable backend in snek

## Goal

Add a unified hosted `mir2llvm` executable builder in [`snek`](/snek) so `snek` transparently compiles and runs Rattle crate binaries (`snek prove --write` print/cases binaries, `snek test` harnesses, `snek_runner`, `snek bench --wall`, and user hosted Rattle programs) natively on any supported non-x86-64 host/OS (`aarch64-linux`, `aarch64-darwin`, and any other 64-bit little-endian Linux) while keeping Rattle's verified native x86-64 backend on `x86_64-linux`, and keeping proving helpers (`mirtext`, `interpret`, `lines`) prebuilt inside the `stdlib` bundle so proving requires zero local LLVM tools.

Non-goals: proving `mir2llvm` or the hosted C runtime, adding a public `--backend` CLI flag on `x86_64-linux` (select backend automatically by host; keep x86-64 `mir2llvm` differential cross-checks in tests), replacing Rattle's verified native x86-64 backend on `x86_64-linux`, executing `asm fn` x86-64 assembly blocks on non-x86-64 CPUs (refuse loudly), or Windows hosted executables.

## Plan

Decided 2026-12-26 (maintainer, `/quest-plan`):
- ✅ Build one unified `mir2llvm` hosted executable builder in `snek` covering all non-x86-64 Rattle binaries (`snek prove --write` crate binaries, `snek test` harnesses, `snek_runner`, `snek bench --wall`, and user hosted binaries), landing **before** `snek-multi-arch-proving.md` and `macos-arm64-proving.md` so non-x86-64 `snek prove --write` and `snek test` never hit `Exec format error` trying to execute x86-64 ELFs (rejected: limiting `mir2llvm` fallback to internal proving helpers only; exposing a public `--backend llvm` CLI flag).

Implementation steps:

- **Shared `snek` hosted executable builder (`snek/src/hosted_llvm.rs`):**
  - Given a crate's exported hosted MIR (produced via `rattle mir` / `rattle/hosted`), lower via `rattle_ir::pkg::hosted` + `rattle_lower::mono::lower` -> `mir2llvm::hosted` + `translate_units` + `units::objects`, compile `mir2llvm/src/runtime.c` + `hosted.c` for the host triple, and link a native host executable cached by content hash in `~/.cache/snek`.
  - **Explicit LLVM toolchain contract:** on non-x86-64 hosts, check for the required LLVM tools (`clang`, `opt`, `llc`, matching `mir2llvm/src/tools.rs`) only when compiling a user/crate executable via `mir2llvm` (NOT during ordinary proving/printing that uses prebuilt `rattle`/`mirtext`/`interpret`/`lines` from the `stdlib` bundle!). If `clang`/`opt`/`llc` are absent or incompatible on a standalone non-Nix machine, refuse loudly with an actionable diagnostic naming the missing tool(s) and required LLVM version.
  - **Host-based selection:**
    - `x86_64-linux`: use Rattle's verified native x86-64 backend automatically (keep `mir2llvm` cross-checking inside `snek` tests).
    - Non-x86-64 hosts supported by `mir2llvm` hosted mode (`aarch64-linux`, other 64-bit LE Linux, and `aarch64-darwin` once [`/quest/m19/mir2llvm-darwin-hosted-runtime.md`](/quest/m19/mir2llvm-darwin-hosted-runtime.md) lands): compile and run Rattle binaries automatically via `mir2llvm` hosted mode.
    - Crates using native x86-64 `asm fn` or unsupported syscalls: refuse loudly naming the construct.
- **Wire every `snek` executable-running path onto the unified builder:**
  - `snek prove --write` (crates that execute a compiled program during MIR printing/recording, [`snek/src/plan.rs`](/snek/src/plan.rs#L1388-L1400)) and `snek test` native harnesses ([`snek/src/plan.rs`](/snek/src/plan.rs#L1581-L1589)): replace x86-64-only `rattle build` execution on non-x86-64 with the unified `mir2llvm` hosted builder so `just mir --upload` and `snek test` work end-to-end on ARM64 Linux and macOS.
  - `snek_runner` ([`/quest/m12/snek-native-rattle.md`](/quest/m12/snek-native-rattle.md)): allow `snek_runner` to build and run via the unified builder on non-x86-64 hosts once ready.
  - `snek bench --wall` and hosted program execution (`snek/src/bench.rs`, `snek/src/main.rs`): build and run via `mir2llvm` on non-x86-64 hosts (clearly labeling output as `tested (mir2llvm)` rather than `verified x86-64 ELF`).
  - Keep proving helpers (`mirtext`, `interpret`, `lines`) packaged prebuilt inside the per-arch `stdlib-<sha>.tar.zst` bundle (so zero-Nix proving needs no local `opt`/`llc`), while also allowing the unified builder to rebuild them from source during `stdlib` bundle creation.
- **Verification (proven vs tested):**
  - **Proven:** nothing new (Rattle proves MIR only; `mir2llvm` + hosted C runtime are tested).
  - **Tested only:** on `azure-arm` (`aarch64-linux`), verify the unified builder compiles and runs hosted Rattle fixtures (`mir2llvm/tests/hosted` / sample crate binary, `snek bench --wall` target, and missing-LLVM refusal test) matching x86-64 reference output differentially; on `azure-x64` (`x86_64-linux`), verify default native x86-64 backend behavior is unchanged and internal `mir2llvm` differential test matches native output; run `just ci` on both hosts.

## Related

- [Build native `aarch64-linux` `rattle`, `mirtext`, `interpret`, and `lines` via `mir2llvm` and verify MIR parity](/quest/m19/arm64-rattle-build-and-parity.md) - exercises the hosted CGU build path on `compiler/cli/rattle`
- [Enable native `aarch64-linux` proving and `mir --upload` in `snek`](/quest/m19/snek-multi-arch-proving.md) - requires this builder so `snek prove --write` and `snek test` work natively on `aarch64-linux`
- [Add Darwin (macOS) hosted runtime support to `mir2llvm`](/quest/m19/mir2llvm-darwin-hosted-runtime.md) - extends this builder to `aarch64-darwin`
- [Enable native `aarch64-darwin` proving on macOS via `mir2llvm`](/quest/m19/macos-arm64-proving.md) - requires this builder on macOS
- [Let the native runner decide by default](/quest/m12/snek-native-rattle.md) - benefits from non-x86-64 `snek_runner` builds

## Hosts

- linux
- aarch64 - exercises non-x86-64 automatic `mir2llvm` hosted execution natively
- x86_64 - verifies default native x86-64 backend and differential test parity
