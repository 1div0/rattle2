# [M] Typed mir2llvm options, ModuleMeta verification, and 128-bit/hosted ABI guards

## Goal

Make silent miscompilation, silent ASan bypass, `SIGILL` from stringly-typed CPU features, unproved host-libcall leakage, and hosted syscall prototype drift unrepresentable or fail-closed in [`mir2llvm`](/mir2llvm):

1. **Seal `ProvenProgram`, split `NativeTarget` vs `Wasm32`, and replace stringly-typed `cpu`/`features` + broken `has_ssse3()` denylist:** require a proof witness (or explicit `UnprovedProgram::assume_proven_for_testing`) for `Facts::ALL`, make 64-bit-only options unrepresentable on `Wasm32`, and replace raw `cpu: String`/`features: String` + the open-world `WITHOUT_SSSE3` denylist (`mir2llvm/src/target.rs:84-98`) with per-architecture typed CPU profiles & feature bitflags driving LLVM IR attributes, intrinsic selection, and `wasm-opt` from one source of truth.
2. **Embed `ModuleMeta` inside `Module` to stop silent ASan bypass and target/image mismatch:** record `{ target, cpu, features, is_sanitized, has_debug, image, facts }` inside `Module` and fail closed in `Library::build`, `units::objects*`, and `hosted::objects*` on any mismatch with build `Options`, calling `options.check()` and checking `level <= 3`.
3. **Fail closed on unsupported 64-bit 128-bit libcalls:** refuse 64-bit `f32`/`f64 -> i128`/`u128` casts (`__fix*fti`) and `i128` overflowing/saturating `mul` (`__muloti4`) in [`mir2llvm/src/code.rs`](/mir2llvm/src/code.rs) where there is no corresponding native wrapper, to avoid silently pulling unproved host `libgcc`/`compiler-rt` or failing late at link time.
4. **Eliminate symbol collisions, revert Apple/Windows `whole::thinlto` to ELF-only, and eliminate `hosted.rs` <-> `hosted.c` prototype drift:** check unified symbol uniqueness across `exports`/`binding.exports`/`foreign`/`mir2llvm_*`, prefix `units.rs` hidden symbols per program, restrict `Target::supports_thinlto()` to ELF/Linux targets (`ld.lld -r`) and delete the untested, buggy 90-line Apple/Windows `llvm-lto2` branch in [`mir2llvm/src/whole.rs`](/mir2llvm/src/whole.rs), untangle `Options.no_builtins` overriding `is_small`'s `alwaysinline` in [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs), and generate `hosted.h` from `hosted.rs::CALLS` compiled into `hosted.c` under `-Werror`.

Non-goals: implementing and proving `__fix*fti` or adding a native `__muloti4` wrapper (the [proven helper](/rattle/mir2llvm_wide) already has a wasm32 wrapper), fixing C/JNI `entering.rs`/`crossing.rs` entry validation (owned by [`harden-c-and-jni-boundary-validation.md`](/quest/m13/harden-c-and-jni-boundary-validation.md)), or replacing `mir2llvm`'s IR emitter with a typed AST (spiked in [`spike-typed-mir2llvm-ir.md`](/quest/m21/spike-typed-mir2llvm-ir.md)).

## Plan

Decided 2026-12-29 (maintainer, `/quest-plan` 24h PR audit):
- ✅ Revert `Target::supports_thinlto()` to ELF/Linux-only (`ld.lld -r`) and delete the untested 90-line Apple/Windows `llvm-lto2` branch landed in PR [#631](https://github.com/kixel-ai/snek/pull/631) ([`mir2llvm/src/whole.rs`](/mir2llvm/src/whole.rs)) rather than patching its duplicate `,px` prevailing-symbol and unquoted-response-file bugs: hosted executables ship on Linux (`VISION.md`) while Apple/Windows ship FFI libraries via `whole::link` (rejected: keeping and patching the Apple/Windows `llvm-lto2` branch).

Decided 2026-12-28 (maintainer, `/quest-plan`, PR `#659`):
- ✅ Replace `cpu: String` / `features: String` and `WITHOUT_SSSE3` denylist with explicit typed per-architecture CPU profiles and feature enums (`X64Cpu`/`X64Features`, `Arm64Cpu`/`Arm64Features`, `Wasm32Features`) with CLI parsers at the boundary (`snek c` / `snek js` / `mir2llvm/examples/*`), so cross-arch strings (`LinuxArm64` + `"x86-64-v3"`) and unknown CPUs defaulting to SSSE3 (`"prescott"` -> `SIGILL`) become impossible (rejected: expanding `WITHOUT_SSSE3` with more CPU names).
- ✅ Refuse 64-bit `f32`/`f64 -> i128`/`u128` and `i128` overflowing/saturating `mul` fail-closed in `code.rs` now (plus add a CI link test against empty stubs verifying zero unresolved `compiler-rt`/`libgcc` symbols) rather than silently linking unproved host `libgcc`/`compiler-rt` (rejected: leaving host `libgcc` fallback silent).
- ✅ Generate `hosted.h` from `hosted.rs::CALLS` (via build/test check or `include!`) and `#include` it in `hosted.c` under `-Werror` so syscall table drift fails at C compile time; leave replacing `snek/src/hosted_llvm.rs`'s 6 hardcoded compiler item hashes (`PR #636` class) and `mir2llvm/src/body.rs:1098`'s magic `"#7d1"` static path to a follow-up once `rattle/mirtext` (and `kixel-ai/rattle` if `verdict --mir` omits them) exports named hosted `extern "C"` symbols and runtime hooks (rejected: keeping parallel unverified `CALLS` and `hosted.c` tables).

Implementation steps:

1. **Typed targets, CPU profiles, features, and `ProvenProgram` witness ([`mir2llvm/src/target.rs`](/mir2llvm/src/target.rs), [`mir2llvm/src/lib.rs`](/mir2llvm/src/lib.rs), [`mir2llvm/src/vector.rs`](/mir2llvm/src/vector.rs), [`mir2llvm/src/web/package.rs`](/mir2llvm/src/web/package.rs)):**
   - Split `Target` into `NativeTarget` (64-bit targets) vs `Wasm32` (or make `Options` an enum `NativeOptions` / `WasmOptions`) so `Facts`, `is_checked`, `is_sanitized`, `has_debug`, and `Lto::Thin` are statically unrepresentable on `wasm32`, `is_small` is wasm32-only, and `Options.no_builtins` no longer secretly overrides `is_small`'s `alwaysinline` suppression in [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs) (PR [#688](https://github.com/kixel-ai/snek/pull/688)).
   - Replace `cpu: String` and `features: String` with typed per-arch CPU + feature sets; derive `llvm_features()`, `has_ssse3()`, `has_bmi2()`, `has_sha256()`, ARM64 `+crypto` -> `+aes,+sha2`, and `wasm-opt`'s `--enable-simd` (fixing `web/package.rs:176-179` ignoring trailing `-simd128`!) from that single typed representation.
   - Gate `Facts::ALL` (and non-empty `Facts`) behind a `ProvenProgram` witness type (constructible from `VerifiedPackage` or via an explicit test-only `UnprovedProgram::assume_proven_for_testing` constructor).

2. **Embed `ModuleMeta` and validate every build/link boundary ([`mir2llvm/src/lib.rs`](/mir2llvm/src/lib.rs), [`mir2llvm/src/library.rs`](/mir2llvm/src/library.rs), [`mir2llvm/src/units.rs`](/mir2llvm/src/units.rs), [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs), [`mir2llvm/src/whole.rs`](/mir2llvm/src/whole.rs)):**
   - Store private `ModuleMeta { target, cpu, features, is_sanitized, has_debug, image, facts }` inside `Module` (and `Units`).
   - Verify exact `ModuleMeta` agreement with build `Options` in `Library::build`, `units::objects*`, and `hosted::objects*` (preventing `is_sanitized: false` IR from passing through `opt -passes=asan` silently with 0 sanitized Rattle functions, and preventing cross-target/hosted-vs-library linking!), and enforce `options.check()` + `level <= 3` on every path.
   - Check unified symbol uniqueness in `lib.rs::check` across `request.exports`, `request.binding.exports`, `foreign`, `main`, and reserved `mir2llvm_*` prefixes.
   - Prefix `units.rs` `hidden` symbols (`@f0.*`, `@s0.*`, `@table.0`, `@dyn0`) with a per-program hash so linking two separately compiled `translate_units` builds never collides.
   - Restrict `Target::supports_thinlto()` ([`mir2llvm/src/target.rs`](/mir2llvm/src/target.rs)) to ELF targets (`LinuxX64`, `LinuxArm64`, `AndroidX64`, `AndroidArm64`) and delete the untested Apple/Windows `llvm-lto2` branch in [`mir2llvm/src/whole.rs`](/mir2llvm/src/whole.rs) (`whole.rs:113-198`), keeping the `ld.lld -r` ELF ThinLTO path fail-closed on non-ELF targets.

3. **Fail closed on unsupported 64-bit 128-bit libcalls and generate `hosted.h` ([`mir2llvm/src/code.rs`](/mir2llvm/src/code.rs), [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs), [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c)):**
   - In `code.rs:945-966` and `code.rs:431-443`, fail closed on 64-bit `f32`/`f64 -> i128`/`u128` casts (`__fix*fti`) and `i128` overflowing/saturating `mul` (`__muloti4`) on targets without a matching wrapper. LLVM 23 inlines the integer operation on x64 and ARM64. Only wasm32 links the `__muloti4` wrapper today.
   - Generate `mir2llvm/src/hosted.h` from `hosted.rs::CALLS` (asserting freshness in a unit test) and `#include "hosted.h"` in `hosted.c` compiled with `-Werror` so arity/type drift between Rust and C fails compilation.

4. **Verification (proven vs validated vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged.
   - **Validated / Tested only:** Add unit/integration tests in `mir2llvm/tests/` covering: (a) rejecting unknown/cross-arch CPU/feature strings and `cpu = "prescott"` never emitting `pshuf.b`, (b) `Library::build` / `units::objects` failing closed when `ModuleMeta.is_sanitized` or `target` disagrees with build `Options` or `level > 3`, (c) `code.rs` refusing 64-bit float->128-bit and `i128` overflowing/saturating mul, plus a link check ensuring zero unresolved `compiler-rt`/`libgcc` symbols, (d) cross-namespace export collision refused, (e) `Lto::Thin` failing closed on Apple/Windows targets while ELF ThinLTO keeps passing, and (f) `hosted.h` matching `hosted.rs::CALLS` and compiling cleanly with `-Werror`. Run `just ci`.

## Required

- [Unify strict snek.toml parsing and seal rattle-ir, rattle-lower, and mir2rs typestates](/quest/m9/shared-strict-manifest-and-typestate-ir.md) - introduces `VerifiedPackage`, which `ProvenProgram` wraps to gate `Facts::ALL`

## Related

- [Harden mir2llvm C and JNI boundary validation under Facts::ALL](/quest/m13/harden-c-and-jni-boundary-validation.md) - sibling `mir2llvm` crossing/JNI soundness quest
- [Spike pure-Rust typed mir2llvm-ir AST shared with mir2llvm-tv and precompiled runtime.bc](/quest/m21/spike-typed-mir2llvm-ir.md) - sibling `mir2llvm` IR architecture spike

## Hosts

- linux - runs `mir2llvm` tests, ThinLTO/hosted C builds, and `just ci`
