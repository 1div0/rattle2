# [M] Use mir2llvm as universal non-x86-64 hosted executable backend in snek

## Goal

Add a unified hosted `mir2llvm` executable builder in [`snek`](/snek) so `snek` transparently compiles and runs Rattle crate binaries (`snek test` native harnesses, `snek_runner`, `snek bench --wall`, user hosted Rattle programs, and helper rebuilds when `mirtext`/`interpret`/`lines` sources change) natively on any supported non-x86-64 host/OS (`aarch64-linux`, `aarch64-darwin`, and any other 64-bit little-endian Linux) while keeping Rattle's verified native x86-64 backend on `x86_64-linux`, and keeping ordinary `snek prove` / `prove --check` / `prove --write` printing free of local LLVM tool dependencies on non-x86-64 hosts.

Non-goals: proving `mir2llvm` or the hosted C runtime, adding a public `--backend` CLI flag on `x86_64-linux` (select backend automatically by host; keep x86-64 `mir2llvm` differential cross-checks in tests), replacing Rattle's verified native x86-64 backend on `x86_64-linux`, executing `asm fn` x86-64 assembly blocks on non-x86-64 CPUs (refuse loudly), or Windows hosted executables.

## Plan

Decided 2026-12-26 (maintainer, `/quest-plan`):
- ✅ Build one unified `mir2llvm` hosted executable builder in `snek` covering all non-x86-64 Rattle binaries (`snek test` harnesses, `snek_runner`, `snek bench --wall`, user hosted binaries, and helper rebuilds), landing **before** `snek-multi-arch-proving.md` and `macos-arm64-proving.md`, while skipping the discarded `"./$crate" >/dev/null` smoke execution during MIR printing on non-x86-64 hosts (`rattle/print.sh:20`, where `calls.txt`/`cases.txt` via Rattle's interpreter already cover execution) so standalone `snek prove --check` / `prove --write` and `release.yml` runners require zero local LLVM tools (rejected: limiting `mir2llvm` fallback to internal proving helpers only; exposing a public `--backend llvm` CLI flag; requiring pinned LLVM in standalone `release.yml` jobs).

Implementation steps:

- **Shared `snek` hosted executable builder (`snek/src/hosted_llvm.rs`):**
  - Given a crate's exported hosted MIR (produced via `rattle mir` / `rattle/hosted`), lower via `rattle_ir::pkg::hosted` + `rattle_lower::mono::lower` -> `mir2llvm::hosted` + `translate_units` + `units::objects`, compile `mir2llvm/src/runtime.c` + `hosted.c` for the host triple, and link a native host executable cached by content hash in `~/.cache/snek`.
  - **Explicit LLVM toolchain contract:** check for required LLVM tools (`clang`, `opt`, `llc`, matching `mir2llvm/src/tools.rs`) ONLY when compiling a native executable via `mir2llvm` (NOT during ordinary proving/printing when prebuilt `rattle`/`mirtext`/`interpret`/`lines` in the `stdlib` bundle match current helper source hashes!). If `clang`/`opt`/`llc` are absent or incompatible on a standalone non-Nix machine, refuse loudly with an actionable diagnostic naming the missing tool(s) and required LLVM version.
  - **Host-based selection:**
    - `x86_64-linux`: use Rattle's verified native x86-64 backend automatically (keep `mir2llvm` cross-checking inside `snek` tests).
    - Non-x86-64 hosts supported by `mir2llvm` hosted mode (`aarch64-linux`, other 64-bit LE Linux, and `aarch64-darwin` once [`/quest/m19/mir2llvm-darwin-hosted-runtime.md`](/quest/m19/mir2llvm-darwin-hosted-runtime.md) lands): compile and run Rattle binaries automatically via `mir2llvm` hosted mode.
    - Crates using native x86-64 `asm fn` or unsupported syscalls: refuse loudly naming the construct.
- **Wire every `snek` executable-running path cleanly:**
  - **MIR printing (`rattle/print.sh:20` / Rust printing step from `snek-drop-bwrap-sandbox.md`):** on `x86_64-linux`, keep running `./$crate >/dev/null` against the already-built x86-64 ELF; on non-x86-64 hosts, skip that discarded smoke execution (since stdout is discarded and `calls.txt`/`cases.txt` via `interpret` already exercise the crate's functions!) so `snek prove --check` and `snek prove --write` on ARM64 Linux, macOS, and `release.yml` runners need zero local LLVM (`opt`/`llc`).
  - **Prebuilt helper hash verification + fallback rebuild:** when a `stdlib` bundle provides prebuilt `mirtext`, `interpret`, or `lines` binaries with a `helpers.sha256` manifest, verify each binary's recorded source hash against the current `rattle/mirtext`, `rattle/interpret`, and `rattle/lines` sources before use — if the hash matches, run the prebuilt binary directly with zero LLVM; if the sources were edited locally, rebuild the helper through the unified `mir2llvm` builder (or refuse loudly naming the hash mismatch if LLVM tools are absent), never silently reusing a stale helper binary.
  - **`snek test` native harnesses ([`snek/src/plan.rs`](/snek/src/plan.rs#L1581-L1589)), `snek_runner` ([`/quest/m12/snek-native-rattle.md`](/quest/m12/snek-native-rattle.md)), and `snek bench --wall` / hosted programs ([`snek/src/bench.rs`](/snek/src/bench.rs), [`snek/src/main.rs`](/snek/src/main.rs)):** compile and execute automatically via the unified `mir2llvm` hosted builder on non-x86-64 hosts (clearly labeling output as `tested (mir2llvm)` rather than `verified x86-64 ELF`).
- **Verification (proven vs tested):**
  - **Proven:** nothing new (Rattle proves MIR only; `mir2llvm` + hosted C runtime are tested).
  - **Tested only:** on `azure-arm` (`aarch64-linux`), verify the unified builder compiles and runs hosted Rattle fixtures (`mir2llvm/tests/hosted` / sample crate binary, `snek bench --wall` target, stale helper-hash fallback rebuild, and missing-LLVM refusal test) matching x86-64 reference output differentially, AND verify `snek prove --check` / `prove --write` printing succeeds with `opt`/`llc` absent from `PATH`; on `azure-x64` (`x86_64-linux`), verify default native x86-64 backend behavior is unchanged and internal `mir2llvm` differential test matches native output; run `just ci` on both hosts.

## Related

- [Build native `aarch64-linux` `rattle`, `mirtext`, `interpret`, and `lines` via `mir2llvm` and verify MIR parity](/quest/m19/arm64-rattle-build-and-parity.md) - exercises the hosted CGU build path on `compiler/cli/rattle`
- [Enable native `aarch64-linux` proving and `mir --upload` in `snek`](/quest/m19/snek-multi-arch-proving.md) - requires this builder for `snek test` and helper fallback on `aarch64-linux`
- [Add Darwin (macOS) hosted runtime support to `mir2llvm`](/quest/m19/mir2llvm-darwin-hosted-runtime.md) - extends this builder to `aarch64-darwin`
- [Enable native `aarch64-darwin` proving on macOS via `mir2llvm`](/quest/m19/macos-arm64-proving.md) - requires this builder on macOS
- [Let the native runner decide by default](/quest/m12/snek-native-rattle.md) - benefits from non-x86-64 `snek_runner` builds

## Hosts

- linux
- aarch64 - exercises non-x86-64 automatic `mir2llvm` hosted execution natively
- x86_64 - verifies default native x86-64 backend and differential test parity
