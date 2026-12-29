# [M] Validate 64-bit targets, feature-gated SIMD IR, and units.rs splitting in mir2llvm-tv

## Goal

Extend [`mir2llvm-tv`](/mir2llvm-tv) so its SMT translation validation covers the non-x86-64 targets, feature-gated vector IR, and multi-unit splitting that `mir2llvm` emits:

- **64-bit targets shipped by `snek c`:** validate `Target::LinuxArm64` (already declared in [`mir2llvm-tv/src/llvm.rs`](/mir2llvm-tv/src/llvm.rs#L10-L15), including its default `llvm.aarch64.neon.tbl1` swizzle lowering in [`mir2llvm/src/vector.rs`](/mir2llvm/src/vector.rs#L318-L325)) and the remaining 64-bit C-library triples (`MacArm64`, `MacX64`, `IosArm64`, `IosSimulatorArm64`, `AndroidX64`, `AndroidArm64`, `WindowsX64`, `WindowsArm64`) by accepting their exact data layouts, triples, and target scalar-extension rules.
- **Feature-gated IR paths that actually emit distinct instructions today:** validate x86-64 `+ssse3` / `x86-64-v3` (`llvm.x86.ssse3.pshuf.b.128`) and `wasm32` `+simd128` (`llvm.wasm.swizzle`, used by `mir2llvm/examples/web --features +simd128`).
- **Multi-unit splitting ([`mir2llvm/src/units.rs`](/mir2llvm/src/units.rs#L99-L108)):** validate split CGU output (`hidden` vs `internal` linkage, `available_externally hidden` cross-unit copies of `<= 64`-statement functions, cross-unit declarations, and shared vtable home/copy linkage) against MIR — validating the shared `units.rs` splitter used by `rattle/bootstrap-arm64.sh` (`hosted::translate_units`), `mir2llvm/bench`, and ThinLTO from PR [#631](https://github.com/kixel-ai/snek/pull/631).
- **Bounded CI cost:** keep `[tests.mir2llvm-tv]` in [`quest.toml`](/quest.toml#L705-L746) cheap (targeting `<= 15s` incremental wall/CPU overhead) via representative target/feature/unit checks in the gate, plus `--all-targets` for full cross-target sweeps on demand.

Non-goals: running `mir2llvm-tv` over every crate × every target in CI, validating redundant features that change no emitted instruction today (`+avx2` vs `+ssse3`, `+neon` on AArch64 — future AVX2/NEON codec/crypto intrinsics are owned by [`lower-codec-simd-and-masked-ops.md`](/quest/m21/lower-codec-simd-and-masked-ops.md) and [`lower-crypto-simd-and-zeroize.md`](/quest/m21/lower-crypto-simd-and-zeroize.md)), validating `opt`/`llc`/linker passes (Alive2 was empirically dropped in `17ec06edbe`), validating `--debug` metadata, or validating `extern "Rust"` hosted shims.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`; refined in PR `#630` review):
- ✅ Validate `aarch64-linux` + remaining 64-bit triples shipped by `snek c`, the feature-gated vector lowerings that actually change emitted IR today (`+ssse3`/`x86-64-v3`, `wasm32 +simd128`, default AArch64 `tbl1`), and the shared `units.rs` multi-CGU splitter, keeping CI fast via representative checks (rejected: leaving `aarch64` validated only on `bits.mir` and `units.rs` unvalidated; adding no-op `+avx2`/`+neon` entries; multiplying every crate across all 10 targets in CI).
- ✅ Keep Alive2 on `opt -O3` a non-goal (already empirically dropped in `17ec06edbe`: nixpkgs still pins Alive2 `21.0` against LLVM `23.1.6`, failing on LLVM 23 IR, `-O3` IPO, and timing out/OOMing on leaf functions).

Implementation steps:

1. **64-bit target triples, default AArch64 vector intrinsics & ABI extension rules ([`mir2llvm-tv/src/llvm.rs`](/mir2llvm-tv/src/llvm.rs), [`mir2llvm-tv/src/target.rs`](/mir2llvm-tv/src/target.rs), [`mir2llvm-tv/src/module.rs`](/mir2llvm-tv/src/module.rs)):**
   - Extend `llvm::Target` with exact datalayout/triple headers and allowlisted runtime declarations for Darwin (`MacArm64`, `MacX64`, `IosArm64`, `IosSimulatorArm64`), Android (`AndroidX64`, `AndroidArm64`), and Windows (`WindowsX64`, `WindowsArm64`), keeping the strict allowlist so unexpected lines/attributes still fail loud.
   - Add exact bitvector semantics in [`mir2llvm-tv/src/target.rs`](/mir2llvm-tv/src/target.rs) for `llvm.aarch64.neon.tbl1.v8i8` / `v16i8` (already emitted by default on all ARM64 targets in [`mir2llvm/src/vector.rs:318-325`](/mir2llvm/src/vector.rs#L318-L325)) and `llvm.wasm.swizzle` ([`vector.rs:338-345`](/mir2llvm/src/vector.rs#L338-L345)).
   - Match `module.rs::by_value` ([`mir2llvm-tv/src/module.rs:1019-1030`](/mir2llvm-tv/src/module.rs#L1019-L1030)) to each target's exact C scalar extension rules (`signext`/`zeroext` on SysV/Apple, `zeroext` on `bool` for Windows x64, none on Linux/Android/Windows ARM64 — independently checked against [`mir2llvm/src/abi.rs:156-173`](/mir2llvm/src/abi.rs#L156-L173)).
   - Add negative controls in [`mir2llvm-tv/tests/controls.rs`](/mir2llvm-tv/tests/controls.rs) confirming `mir2llvm-tv` rejects wrong scalar extensions on ARM64 Linux vs macOS ARM64 and Windows x64, and mis-lowered `tbl1`/`wasm.swizzle` lanes.

2. **Multi-unit (`units.rs`) validation ([`mir2llvm-tv/src/llvm.rs`](/mir2llvm-tv/src/llvm.rs), [`mir2llvm-tv/src/module.rs`](/mir2llvm-tv/src/module.rs)):**
   - Add a multi-unit parser/checker entry point in `mir2llvm-tv` that validates `Vec<String>` emitted by [`mir2llvm::translate_units`](/mir2llvm/src/units.rs#L99-L108):
     - Verify every symbol has exactly one strong definition (`hidden` if referenced from another unit, `internal` otherwise; no accidental public visibility outside declared exports), every cross-unit `declare` matches the strong definition's exact signature and calling convention, and every `available_externally hidden` copy (functions and vtables) matches the strong definition / validates against the same MIR item.
     - Merge validated definitions into a whole-program `llvm::Module` and run the standard lockstep + `all_tables` + `Unreached` checks.
   - Add negative controls catching a diverged `available_externally` copy, a missing `hidden` cross-unit definition, a duplicate strong definition, and a mismatched cross-unit `declare` signature.

3. **CI-budgeted gate & documentation ([`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml), [`mir2llvm-tv/src/main.rs`](/mir2llvm-tv/src/main.rs), [`docs/mir2llvm.md`](/docs/mir2llvm.md)):**
   - Keep default `just ci` (`[tests.mir2llvm-tv]`) fast with representative checks instead of a Cartesian product:
     - `linux-arm64` on `spike`, `boundary`, `wire_simd`, `h264_transform`, and `moq_wire`.
     - Feature-gated swizzle/vector builds on `wire_simd` and `h264_transform` (`linux-x64` with `--cpu x86-64-v3`, `wasm32` with `--features +simd128`).
     - 4-unit `translate_units` validation on `boundary` and `moq_wire` (`linux-x64` and `linux-arm64`).
     - One smoke crate (`spike`) across Darwin/Android/Windows 64-bit triples.
   - Add `--all-targets` to `mir2llvm-tv` CLI for full sweeps on demand.
   - Update [`docs/mir2llvm.md`](/docs/mir2llvm.md#each-function-against-its-mir) to list exact newly validated targets, features, and multi-unit checks while keeping `opt`/`llc`/linker/hosted/debug explicitly **tested only**.

## Related

- [Validate C Binding (crossing.rs) and web (web.rs) export shims in mir2llvm-tv](/quest/m12/mir2llvm-tv-crossing-and-web-shims.md) - sibling `m12` verification quest covering boundary wrappers
- [Expand mir2llvm-tv shipping crate coverage and add optional snek tv CLI](/quest/m12/mir2llvm-tv-shipping-coverage-and-snek-tv.md) - sibling `m12` quest broadening crate coverage and CLI access
- [ThinLTO and standalone hosted allocator implementation](https://github.com/kixel-ai/snek/pull/631) - landed; [`mir2llvm-thinlto-and-hosted-allocator`](/quest/m21/mir2llvm-thinlto-and-hosted-allocator.md) retains the unavailable cross-host measurements
- [Add two-tier differential MIR fuzzer across interpreter, mir2llvm -O0/-O3, mir2rs, and mir2llvm-tv](/quest/m12/mir2llvm-differential-fuzzer.md) - complementary post-`opt` and `mirtext` differential check

## Hosts

- linux - runs `mir2llvm-tv` (`nix develop .#tv` with Z3 and Bitwuzla) and `just ci`
