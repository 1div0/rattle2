# [M] Model JNI entry contracts and GetDirectBufferAddress in mir2llvm-tv

## Goal

Model JNI `jlong` entry contracts (`*_Native_contract`, `*_address`, and `Java_*` exports) and `jni_raw::address` (`GetDirectBufferAddress`, `JNINativeInterface` vtable slot 230) in [`mir2llvm-tv`](/mir2llvm-tv) with negative controls so [`rattle/gates_kt`](/rattle/gates_kt) and [`rattle/slab_kt`](/rattle/slab_kt) pass pre-`opt` SMT translation validation across all supported native targets and `[excluded]` in [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml) is emptied.

Non-goals: weakening `mir2llvm-tv`'s plain C or web `Cast::IntToPtr` / `Cast::PtrToInt` / `Cast::Trunc` / pointer-step refusals, validating JVM/ART or generated Kotlin wrappers in SMT (which remain tested only), or rewriting Kotlin bindings to call the plain C ABI.

## Plan

Decided 2026-12-29 (`/quest-import` triage for [`#742`](https://github.com/kixel-ai/snek/issues/742)):
- ✅ Model explicit JNI boundary contracts (`jlong` entries, entry guards, and vtable-slot-230 `GetDirectBufferAddress`) in `mir2llvm-tv` with negative controls so `gates_kt` and `slab_kt` leave `[excluded]` in `mir2llvm-tv/coverage.toml` (rejected: keeping the two permanent JNI crates tested-only, which leaves 86 internal functions and `crossing/jni.rs` unvalidated; calling the plain C ABI from Kotlin, which conflicts with `VISION.md` and Android ART).

Verified baseline on `main` (plus pending prerequisites `#739` and `#683`):
- [`mir2llvm-tv/src/llvm.rs:1054-1067`](/mir2llvm-tv/src/llvm.rs#L1054-L1067) refuses `getelementptr ptr, ptr {functions}, i64 230` emitted by [`mir2llvm/src/crossing/jni.rs:29`](/mir2llvm/src/crossing/jni.rs#L29) with `"no rule for steps of Pointer"`.
- [`mir2llvm-tv/src/module/boundary.rs:339-349`](/mir2llvm-tv/src/module/boundary.rs#L339-L349) (`State::step`) only accepts 1-byte pointer steps (`I::Step(1, ...)`), not pointer-sized steps used by the `jni_raw::address` vtable lookup.
- [`mir2llvm-tv/src/module/boundary.rs:444-460`](/mir2llvm-tv/src/module/boundary.rs#L444-L460) (`State::step`) refuses `Cast::IntToPtr` (`"fabricated boundary pointer"`), has no `Cast::PtrToInt` arm (needed by `*_address` at [`mir2llvm/src/crossing/jni.rs:75`](/mir2llvm/src/crossing/jni.rs#L75)), and only allows `Cast::Trunc` from `i8` to `i1` (refusing `trunc i64` to `i8`/`i16`/`i32` at [`mir2llvm/src/crossing/jni.rs:134`](/mir2llvm/src/crossing/jni.rs#L134), e.g., `slab_Cache_new(u32, u32, u64)`).
- [`mir2llvm-tv/src/module/boundary.rs:64-177,800-1037`](/mir2llvm-tv/src/module/boundary.rs#L64-L177) and [`mir2llvm-tv/src/module/boundary/abi.rs:160-300`](/mir2llvm-tv/src/module/boundary/abi.rs#L160-L300) currently only build C and web contracts and have no model for `binding.jni` ([`rattle-lower/src/binding.rs:15`](/rattle-lower/src/binding.rs#L15)) or `jni_raw::address`.

Implementation steps:

1. **Allow pointer-sized GEP steps in [`mir2llvm-tv/src/llvm.rs:1054-1067`](/mir2llvm-tv/src/llvm.rs#L1054-L1067):**
   - Accept `Ty::Pointer => self.target.pointer_bytes()` in the `getelementptr` step-size match while keeping every non-byte, non-`Ty::Bytes`, non-pointer GEP step refused by name.

2. **Permit JNI-only boundary operations in [`mir2llvm-tv/src/module/boundary.rs:339-349,444-460`](/mir2llvm-tv/src/module/boundary.rs#L339-L349) strictly when `binding.jni` is `true`:**
   - Gate every new `State::step` arm strictly on `binding.jni` being `true` (never weakening plain C or web wrappers):
     - `I::Step(ptr_bytes, ...)` (matching `m.llvm.target.pointer_bytes()`) for the `jni_raw::address` vtable lookup,
     - `Cast::IntToPtr` (`i64` -> `ptr`), tracking the converted `jlong` address symbolically under the modeled JNI boundary contract so pointer provenance, null, and alignment guards are still checked rather than treated as arbitrary trusted memory,
     - `Cast::PtrToInt` (`ptr` -> `i64`) for `*_address`,
     - `Cast::Trunc` from `i64` to integer scalar widths (`i8`/`i16`/`i32`, plus `i1` for `bool` after the `< 2` check).

3. **Add explicit JNI export and import contracts ([`mir2llvm-tv/src/module/boundary.rs`](/mir2llvm-tv/src/module/boundary.rs), [`mir2llvm-tv/src/module/boundary/abi.rs`](/mir2llvm-tv/src/module/boundary/abi.rs)):**
   - When `binding.jni` is `true` in `check_c` and `import`, validate the exact JNI wrapper contracts emitted by [`mir2llvm/src/crossing/jni.rs`](/mir2llvm/src/crossing/jni.rs):
     - `*_Native_contract(ptr %env, ptr %class) -> i64`: calls nullary `fastcc i64` target and returns its result.
     - `*_address(ptr %env, ptr %class, ptr %buffer) -> i64`: calls `fastcc ptr` target with `(%env, %buffer)` and returns `ptrtoint ptr to i64`.
     - `Java_*` exports: flat `i64` (`jlong`) arguments + `i64 %out`, validating `crossing/jni.rs`'s entry guards (including the unified `entering.rs` guards from [`harden-c-and-jni-boundary-validation.md`](/quest/m13/harden-c-and-jni-boundary-validation.md) / PR `#683` once landed: `bool < 2`, non-null and alignment on `%out`, buffer-addressed arguments, and non-optional references/slices, empty-slice `(0, 0)` aligned non-null substitution vs `(0, >0)` abort, enum tag checks, borrow-missing checks, and absent-borrow room/result clearing) and byte-exact output writes into `%out`.
     - `jni_raw::address` import: model the 2-level JNI vtable dispatch `(*env)->vtable[230](env, buffer)` against a modeled `GetDirectBufferAddress` contract verifying `%a0` (`env`) dereference, exact linkage slot `230`, argument forwarding `(env, buffer)`, `nounwind`, and pointer return.

4. **Add negative controls and empty `[excluded]` ([`mir2llvm-tv/tests/controls.rs`](/mir2llvm-tv/tests/controls.rs), [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml), [`docs/mir2llvm.md`](/docs/mir2llvm.md)):**
   - Add negative controls in [`mir2llvm-tv/tests/controls.rs`](/mir2llvm-tv/tests/controls.rs) proving `mir2llvm-tv` rejects:
     - wrong vtable slot (`229` instead of `230`) or wrong pointer step width in `jni_raw::address`,
     - wrong `Cast::Trunc` destination width on a `jlong` integer argument,
     - bypassed JNI `bool`, null, alignment, empty-slice, enum-tag, or borrow guard (matching whichever guards `crossing/jni.rs` emits on `main` when implemented, and keeping in lockstep with PR `#683`),
     - `Cast::IntToPtr`, `Cast::PtrToInt`, `i64 -> i32` `Cast::Trunc`, and pointer-sized `I::Step` still refused in plain C exports (confirming no JNI exception leaks outside `binding.jni`),
     - wrong `%out` byte offset or skipped absent-borrow clearing.
   - Move `"rattle/gates_kt"` and `"rattle/slab_kt"` from `[excluded]` into covered `c = true` entries in [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml) (covering Linux x64, Linux ARM64, and Windows x64), leaving `[excluded]` empty while keeping `--check-coverage` fail-closed.
   - Document the explicit JNI boundary assumptions (`jlong` carries valid host addresses, `JNINativeInterface` linkage slot 230 is `GetDirectBufferAddress`, Kotlin caller keeps direct buffers/lenders alive across the call) in [`docs/mir2llvm.md`](/docs/mir2llvm.md).

5. **Verification (proven vs validated vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs for `gates_kt` and `slab_kt` (conditional on their `imports.axioms`) are unchanged.
   - **SMT-validated:** Pre-`opt` LLVM IR for `gates_kt` and `slab_kt` (internal functions + JNI entry/import wrappers) across Linux x64, Linux ARM64, and Windows x64 under the documented JNI boundary assumptions.
   - **Tested only:** Negative controls, `--check-coverage`, `opt`/`llc`/linkers, JVM/ART ABI agreement, and the Kotlin integration tests. Run `just tv --check-coverage --all-targets` and `just ci`.

## Required

- [Expand mir2llvm-tv gate to all permanent crates with fail-closed coverage](/quest/m12/full-corpus-mir2llvm-tv-gate.md) - introduces `[excluded]` and `--check-coverage` in `mir2llvm-tv/coverage.toml` (PR `#739`)

## Closes

- [mir2llvm-tv: model JNI entries so gates_kt and slab_kt are validated](https://github.com/kixel-ai/snek/issues/742)

## Related

- [Harden mir2llvm C and JNI boundary validation under Facts::ALL](/quest/m13/harden-c-and-jni-boundary-validation.md) - unifies `crossing/jni.rs` with `entering.rs` guards and edits `mir2llvm-tv/src/module/boundary.rs` (PR `#683`; kept in `Related` because `quest check` forbids `m12` requiring an `m13` quest)

## Hosts

- linux - runs `mir2llvm-tv` (`nix develop .#tv` with Z3 and Bitwuzla) and `just ci`
