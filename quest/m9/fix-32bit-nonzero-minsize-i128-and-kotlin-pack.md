# [S] Guard 32-bit mir2rs NonZero, native minsize i128 shifts, and Kotlin pack outputs

## Goal

Close three focused soundness, codegen, and packaging defects introduced by PRs [#618](https://github.com/kixel-ai/snek/pull/618), [#688](https://github.com/kixel-ai/snek/pull/688), and [#680](https://github.com/kixel-ai/snek/pull/680):

1. **Close 32-bit UB in `mir2rs` `NonZero` outgoing conversion ([`mir2rs/src/surface.rs`](/mir2rs/src/surface.rs)):** check `NonZero::new(...)` and abort on zero on 32-bit targets (where wrapping `usize`/`isize` arithmetic can wrap a 64-bit-proven nonzero value to `0`) instead of unconditionally emitting `core::num::NonZero::new_unchecked`.
2. **Guard native `mir2llvm` `minsize` builds against unresolved `i128` shift helpers ([#690](https://github.com/kixel-ai/snek/issues/690)):** refuse `Options { is_small: true }` on non-`wasm32` targets in [`mir2llvm/src/target.rs`](/mir2llvm/src/target.rs) (or link the proven `mir2llvm_wide` shift helpers whenever `options.is_small`) so native builds cannot emit unresolved `__ashlti3`/`__lshrti3`/`__ashrti3` calls or silently escape to host `libgcc`/`compiler-rt`.
3. **Fix two Kotlin packaging bugs in pure-Rust `snek ffi pack` ([`snek/src/ffi/pack/kotlin.rs`](/snek/src/ffi/pack/kotlin.rs)):** write temporary `classes.jar` inside `temp.path()` instead of leaking it into `libraries/kotlin/classes.jar`, and require `COROUTINES` (`kotlinx-coroutines-core-jvm.jar`) only when `kotlin/Readers.kt` is present.

Non-goals: changing the Kotlin/JNI package namespace `org.kixel.rattle.{name}` in `AndroidManifest.xml` (which intentionally matches the generated Kotlin code in [`snek-ffi/src/kotlin/runtime.kt`](/snek-ffi/src/kotlin/runtime.kt) and JNI symbol prefixes), refactoring `mir2llvm::Options` into split `NativeOptions`/`WasmOptions` types (owned by [`/quest/m21/typed-mir2llvm-options-and-abi-guards.md`](/quest/m21/typed-mir2llvm-options-and-abi-guards.md)), enforcing `check_release` for `--lang web` (owned by [`/quest/m20/fail-closed-release-policy-and-semver-coverage.md`](/quest/m20/fail-closed-release-policy-and-semver-coverage.md)), or proving `mir2llvm_wide` for 32-bit `core`/`alloc`.

## Plan

Decided 2026-12-29 (maintainer, `/quest-plan` 24h PR audit, refined in PR `#701` review):
- ✅ Group these three small, independent bug fixes from PRs `#618`, `#688`, and `#680` into one parallel `[S]` quest that closes [#690](https://github.com/kixel-ai/snek/issues/690) cleanly ahead of `snek-v0.3.0` and `typed-mir2llvm-options-and-abi-guards.md`, while leaving `AndroidManifest.xml`'s `package="org.kixel.rattle.{name}"` unchanged so it stays aligned with `snek-ffi`'s Kotlin and JNI package (rejected: leaving 32-bit `NonZero` UB and Kotlin leaked `classes.jar` / mandatory `COROUTINES` unowned; changing `AndroidManifest.xml` out of sync with `snek-ffi`'s Kotlin/JNI package or planning a breaking Kotlin/JNI package rename right now).

Implementation steps:

1. **Guard `mir2rs` `NonZero` on 32-bit targets ([`mir2rs/src/surface.rs`](/mir2rs/src/surface.rs), [`mir2rs-rt/src/rt.rs`](/mir2rs-rt/src/rt.rs)):**
   - In `mir2rs/src/surface.rs` (`Surface::NonZero` outgoing arm), keep `core::num::NonZero::new_unchecked({value}.f0.f0)` on 64-bit (`#[cfg(target_pointer_width = "64")]`) where Rattle's proof holds, and emit a checked `core::num::NonZero::new({value}.f0.f0).unwrap_or_else(|| rt::abort())` helper on 32-bit (`#[cfg(target_pointer_width = "32")]`).
   - Add a 32-bit Miri/i686 regression test in [`mir2rs/tests/runs.rs`](/mir2rs/tests/runs.rs) returning a `NonZero<usize>` computed via wrapping arithmetic that is nonzero on 64-bit (`(1usize << 16).wrapping_mul(1usize << 16)`) and wraps to `0` on 32-bit, verifying clean abort rather than UB.

2. **Fail closed on native `mir2llvm` `is_small` (closes [#690](https://github.com/kixel-ai/snek/issues/690)) ([`mir2llvm/src/target.rs`](/mir2llvm/src/target.rs), [`mir2llvm/src/libcall.rs`](/mir2llvm/src/libcall.rs)):**
   - Since only `wasm32` (`snek js --size`) uses `is_small` today and [`typed-mir2llvm-options-and-abi-guards.md`](/quest/m21/typed-mir2llvm-options-and-abi-guards.md) plans to keep `is_small` wasm-only, reject `self.is_small && !self.target.is_wasm()` in `Options::check()` with a clear refusal message naming `wasm32`.
   - Add unit/link tests in [`mir2llvm/tests/translate.rs`](/mir2llvm/tests/translate.rs) confirming (a) native `is_small = true` is refused, and (b) native default `i128` shifts (`shl`/`lshr`/`ashr`) produce zero undefined `__ashlti3`/`__lshrti3`/`__ashrti3` symbols.

3. **Fix `snek ffi pack` Kotlin packaging ([`snek/src/ffi/pack/kotlin.rs`](/snek/src/ffi/pack/kotlin.rs), [`snek/src/ffi/pack/test.rs`](/snek/src/ffi/pack/test.rs)):**
   - Keep `AndroidManifest.xml`'s `package="org.kixel.rattle.{name}"` unchanged so it stays aligned with [`snek-ffi/src/kotlin/runtime.kt`](/snek-ffi/src/kotlin/runtime.kt) and JNI symbol prefixes.
   - Write the normalized nested `classes.jar` to `temp.path().join("classes.jar")` instead of `self.root.join("libraries/kotlin/classes.jar")`, so no extra scratch jar leaks into the output directory.
   - Make `COROUTINES` (`kotlinx-coroutines-core-jvm.jar`) optional in `Tools::discover()` (`Option<PathBuf>`) and require it only when `self.bindings("kotlin/Readers.kt").is_file()` (passing only `[&stub]` on `kotlinc -classpath` otherwise).
   - Add unit tests in [`snek/src/ffi/pack/test.rs`](/snek/src/ffi/pack/test.rs) verifying no stray `libraries/kotlin/classes.jar` remains in output and Kotlin packing without `Readers.kt` succeeds without `COROUTINES`.

4. **Verification (proven vs tested):**
   - **Proven:** No Rattle crate sources or MIR change.
   - **Tested only:** `mir2rs` 32-bit Miri/unit tests, `mir2llvm` native shift link & refusal tests, `snek ffi pack` Kotlin unit/consume tests, and `just ci`.

## Closes

- [Guard native mir2llvm minsize builds against unresolved i128 shift helpers](https://github.com/kixel-ai/snek/issues/690)

## Related

- [Typed mir2llvm options, ModuleMeta verification, and 128-bit/hosted ABI guards](/quest/m21/typed-mir2llvm-options-and-abi-guards.md) - subsequently makes `is_small` statically wasm32-only via split option types
- [Release snek-v0.3.0 with macOS proving and universal LLVM backend fallback](/quest/m19/release-snek-v0-3-0.md) - good to land before cutting `snek-v0.3.0` so standalone `snek ffi pack --lang kotlin` ships clean
- [Support zero-copy fixed-array refs, scalar &mut, and NonZero/Range on safe Rust boundaries](https://github.com/kixel-ai/snek/pull/618) - culprit PR for 32-bit `NonZero::new_unchecked`
- [Move wasm32.c 128-bit helpers, byte comparison, and allocator logic into proven Rattle](https://github.com/kixel-ai/snek/pull/688) - related PR exposing `#690`
- [Rewrite snek ffi pack in pure Rust and make it standalone in external repos](https://github.com/kixel-ai/snek/pull/680) - culprit PR for Kotlin packaging defects

## Hosts

- linux - runs `mir2rs` Miri, `mir2llvm`, `snek ffi pack`, and `just ci`
