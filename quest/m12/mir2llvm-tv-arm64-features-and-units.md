# [M] Validate AArch64, CPU feature matrices, and multi-unit splitting in mir2llvm-tv

## Goal

Extend [`mir2llvm-tv`](/mir2llvm-tv) so its SMT translation validation covers the non-default compilation paths that `mir2llvm` actually ships:

- **64-bit targets beyond `x86_64-linux`:** validate `Target::LinuxArm64` (already declared in [`mir2llvm-tv/src/llvm.rs`](/mir2llvm-tv/src/llvm.rs#L10-L15)) and the remaining 64-bit target triples (`MacArm64`, `MacX64`, `IosArm64`, `IosSimulatorArm64`, `AndroidX64`, `AndroidArm64`, `WindowsX64`, `WindowsArm64`) by accepting their exact data layouts, triples, and target scalar-extension rules.
- **CPU feature lowerings:** validate explicit feature-enabled IR (`x86-64-v3`, `+ssse3`, `+avx2`, `+neon`, `+simd128` on SIMD crates) in addition to baseline IR.
- **Multi-unit splitting ([`mir2llvm::translate_units`](/mir2llvm/src/units.rs#L99-L108)):** validate split CGU output (`hidden` vs `internal` linkage, `available_externally hidden` cross-unit copies of `<= 64`-statement functions, cross-unit declarations, and shared vtable home/copy linkage) against the original MIR.
- **Bounded CI cost:** keep `[tests.mir2llvm-tv]` in [`quest.toml`](/quest.toml#L705-L746) cheap (targeting `<= 15s` incremental wall/CPU overhead) by running representative target/feature/unit checks in the gate while exposing `--all-targets` for full cross-target sweeps on demand.

Non-goals: running `mir2llvm-tv` over every crate × every target in CI, validating `opt`/`llc`/linker passes (Alive2 was empirically spiked and dropped in `17ec06edbe`), validating `--debug` metadata, or validating `hosted` Rust-shim executables.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Extend `mir2llvm-tv` to `aarch64-linux` + 64-bit triples, CPU feature builds, and `units.rs` multi-CGU output with representative CI coverage to keep CI fast (rejected: leaving `aarch64` validated only on `bits.mir` and `units.rs` completely unvalidated; multiplying every crate across all 10 targets in CI).
- ✅ Keep Alive2 on `opt -O3` a non-goal (already empirically dropped in `17ec06edbe`: nixpkgs still pins Alive2 `21.0` against LLVM `23.1.6`, failing on LLVM 23 IR, `-O3` IPO, and timing out/OOMing on leaf functions).

Implementation steps:

1. **64-bit target triples & ABI extension rules ([`mir2llvm-tv/src/llvm.rs`](/mir2llvm-tv/src/llvm.rs), [`mir2llvm-tv/src/module.rs`](/mir2llvm-tv/src/module.rs)):**
   - Extend `llvm::Target` with exact datalayout/triple headers and allowlisted runtime declarations for Darwin (`MacArm64`, `MacX64`, `IosArm64`, `IosSimulatorArm64`), Android (`AndroidX64`, `AndroidArm64`), and Windows (`WindowsX64`, `WindowsArm64`), keeping the strict allowlist so unexpected lines/attributes still fail loud.
   - Match `module.rs::by_value` ([`mir2llvm-tv/src/module.rs`](/mir2llvm-tv/src/module.rs#L1019-L1030)) to each target's exact C scalar extension rules (`signext`/`zeroext` on SysV/Apple, `zeroext` on `bool` for Windows x64, none on Linux/Android/Windows ARM64 — independently checked against [`mir2llvm/src/abi.rs`](/mir2llvm/src/abi.rs#L156-L173)).
   - Add negative controls in [`mir2llvm-tv/tests/controls.rs`](/mir2llvm-tv/tests/controls.rs) confirming `mir2llvm-tv` rejects wrong scalar extensions on ARM64 Linux vs macOS ARM64 and Windows x64.

2. **CPU feature validation ([`mir2llvm-tv/src/llvm.rs`](/mir2llvm-tv/src/llvm.rs#L1170-L1200), [`mir2llvm-tv/src/target.rs`](/mir2llvm-tv/src/target.rs)):**
   - Verify any LLVM vector/target intrinsics emitted by `mir2llvm` under `--cpu x86-64-v3`, `+ssse3`, `+avx2`, `+neon`, and `wasm32` `+simd128` have exact bitvector semantics in `target.rs` (refusing unknown intrinsics by name).
   - Add targeted unit tests and gate coverage running `wire_simd` and `h264_transform` with `x86-64-v3` (x86-64), `+neon` (`aarch64-linux`), and `+simd128` (`wasm32`), plus negative controls swapping lanes or feature masks.

3. **Multi-unit (`units.rs`) validation ([`mir2llvm-tv/src/llvm.rs`](/mir2llvm-tv/src/llvm.rs), [`mir2llvm-tv/src/module.rs`](/mir2llvm-tv/src/module.rs)):**
   - Add a multi-unit parser/linker entry point in `mir2llvm-tv` that parses `Vec<String>` emitted by [`mir2llvm::translate_units`](/mir2llvm/src/units.rs#L99-L108):
     - Verify every symbol has exactly one strong definition (`hidden` if referenced from another unit, `internal` otherwise; no accidental public visibility outside declared exports), every cross-unit `declare` matches the strong definition's exact signature and calling convention, and every `available_externally hidden` copy (functions and vtables) is checked against the same MIR item (either byte-identical to the strong definition or validated directly).
     - Merge validated definitions into a whole-program `llvm::Module` and run the standard lockstep + `all_tables` + `Unreached` checks.
   - Add negative controls catching a diverged `available_externally` copy, a missing `hidden` cross-unit definition, a duplicate strong definition, and a mismatched cross-unit `declare` signature.

4. **CI-budgeted gate & documentation ([`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml), [`mir2llvm-tv/src/main.rs`](/mir2llvm-tv/src/main.rs), [`docs/mir2llvm.md`](/docs/mir2llvm.md)):**
   - Keep default `just ci` (`[tests.mir2llvm-tv]`) fast by adding representative checks instead of a Cartesian product:
     - `aarch64-linux` on `spike`, `boundary`, `wire_simd`, `h264_transform`, and `moq_wire`.
     - Feature builds on `h264_transform` and `wire_simd` (`x86-64-v3`, `wasm32 +simd128`).
     - 4-unit `translate_units` validation on `boundary` and `moq_wire` (`x86_64-linux` and `aarch64-linux`).
     - One smoke crate (`spike`) across Darwin/Android/Windows 64-bit triples.
   - Add `--all-targets` to `mir2llvm-tv` CLI for full sweeps on demand.
   - Update [`docs/mir2llvm.md`](/docs/mir2llvm.md#each-function-against-its-mir) to list exact newly validated targets, features, and multi-unit checks while keeping `opt`/`llc`/linker/hosted/debug explicitly **tested only**.

## Related

- [Validate C Binding (crossing.rs) and web (web.rs) export shims in mir2llvm-tv](/quest/m12/mir2llvm-tv-crossing-and-web-shims.md) - sibling `m12` verification quest covering boundary wrappers
- [Expand mir2llvm-tv shipping crate coverage and add optional snek tv CLI](/quest/m12/mir2llvm-tv-shipping-coverage-and-snek-tv.md) - sibling `m12` quest broadening crate coverage and CLI access
- [Add two-tier differential MIR fuzzer across interpreter, mir2llvm -O0/-O3, mir2rs, and mir2llvm-tv](/quest/m12/mir2llvm-differential-fuzzer.md) - complementary post-`opt` and `mirtext` differential check

## Hosts

- linux - runs `mir2llvm-tv` (`nix develop .#tv` with Z3 and Bitwuzla) and `just ci`
