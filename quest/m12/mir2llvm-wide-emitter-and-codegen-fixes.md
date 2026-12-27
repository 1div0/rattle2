# [S] Replace mir2llvm wide IR text rewriting with an Emitter mode and close LLVM/mir2rs/iOS codegen bugs

## Goal

Eliminate the post-emission LLVM IR text-rewriting passes in [`mir2llvm/src/target.rs`](/mir2llvm/src/target.rs#L277-L418), [`mir2llvm/src/library.rs`](/mir2llvm/src/library.rs#L93-L101), and [`mir2llvm/src/units.rs`](/mir2llvm/src/units.rs#L193-L201) (restoring PR `#385`'s invariant and closing 4 P1 ABI/attribute/symbol bugs from `#459`), close `#491`'s SIMD/scalar intrinsic refusal and 128-bit `mir2llvm-tv` coverage gaps, fix `has_debug` bare-name symbol collisions (`#490`), fix `#503`'s 3 unresolved iOS harness bugs, and fix `#398`'s 2 `mir2rs` helper/wrapper name-collision bugs.

Non-goals: rewriting `rattle/mir2llvm_wide`'s proven bit-by-bit 128-bit division loop into Knuth Algorithm D (file a perf issue only if measured in a real crate benchmark), or changing `mir2llvm/src/node.rs`/`python.rs` (owned by `m13` ABI quests).

## Plan

1. **Replace `mir2llvm::wide()` and `units::linked()` IR text rewriting with direct `Emitter` support (`#459`, `#490`)**
   - Add an emitter libcall mode (`Abi::CompilerRt` or `emit_libcalls` option) that emits all 10 compiler-rt wrappers directly without string slicing/replacing in [`mir2llvm/src/target.rs:277-418`](/mir2llvm/src/target.rs#L277-L418) or [`mir2llvm/src/library.rs:93-101`](/mir2llvm/src/library.rs#L93-L101):
     - Attach `#0` to every wrapper (`nounwind`, `target-cpu`, `target-features`, `sanitize_address`, `uwtable`/`frame-pointer`).
     - Emit explicit `, align 8` on Windows x64 indirect `load i128` (`target.rs:372-376`) so LLVM never assumes 16-byte alignment (`movaps`/`#GP`).
     - Keep underlying `mir2llvm_wide` callees `internal` so direct `mir2llvm::wide()` callers (like ARM64 `rattle` via `mir2llvm/examples/hosted.rs`) never leak 8 dead global `mir2llvm_wide_abi_*` symbols.
     - Use proper COFF COMDAT/`linkonce_odr` linkage on Windows (`target.rs:318-322`) so direct `wide()` objects do not collide with `compiler-rt`/builtins.
   - Pass explicit `linkage` into `Emitter::write` instead of `split_once("\ndefine internal ")` rewriting in [`mir2llvm/src/units.rs:193-201`](/mir2llvm/src/units.rs#L193-L201).

2. **Close `mir2llvm` refusal, `has_debug` symbol collision, `hosted.c` C17, and `mir2llvm-tv` gaps (`#491`, `#490`, `#492`)**
   - In [`mir2llvm/src/intrinsic.rs:80-106,135-143`](/mir2llvm/src/intrinsic.rs#L80-L143), require `it.lanes == own.lanes` on `FunnelShl`/`FunnelShr` and `it.lanes.is_none()` on `OverflowingAdd`/`Sub`/`Mul` with scalar carry so unsupported mismatched SIMD/scalar operands are refused cleanly instead of emitting malformed LLVM IR.
   - Add 128-bit and signed (`i8`..`i128`) cases for `bit_deposit`, `bit_extract`, and `carryless_mul` to [`mir2llvm/tests/bits.mir`](/mir2llvm/tests/bits.mir), [`mir2llvm/tests/kit/bits_main.in`](/mir2llvm/tests/kit/bits_main.in), and [`mir2llvm-tv/tests/bits.rs`](/mir2llvm-tv/tests/bits.rs) covering [`mir2llvm/src/code/bits.rs:16-36,85-103`](/mir2llvm/src/code/bits.rs#L16-L103).
   - Disambiguate internal function names from bare C export names and libc symbols (`main`, `abort`, `write`) under `has_debug = true` in [`mir2llvm/src/emit.rs:309-318`](/mir2llvm/src/emit.rs#L309-L318) (e.g., internal prefix when `!path.contains("::")`).
   - Make [`mir2llvm/src/hosted.c:36-146`](/mir2llvm/src/hosted.c#L36-L146) C17-clean (`_Static_assert(..., "")` + named unused params, matching `runtime.c`) and document the `atexit(mir2llvm_destroy_locals)` main-thread TLS drop difference in [`mir2llvm/src/hosted.rs:12`](/mir2llvm/src/hosted.rs#L12).

3. **Fix unresolved iOS harness (`#503`) and `mir2rs` name-collision (`#398`) bugs**
   - Fix all 3 verified unresolved CodeRabbit bugs in [`mir2llvm/tests/programs/ios.py`](/mir2llvm/tests/programs/ios.py#L31-L85): skip expired provisioning profiles (`ExpirationDate <= now`), select a signing identity matching `profile["DeveloperCertificates"]` instead of ambiguous `"Apple Development"`, and pass a bounded local timeout to `devicectl device process launch` so `finally:` always uninstalls `ai.kixel.mir2llvm.test-<uuid>` before `tools::run_within`'s 1200s `SIGKILL`.
   - Fix the 2 verified unresolved Major name collisions from `#398`: allocate collision-free shared-ref helper names in [`mir2rs/src/boundary.rs:804`](/mir2rs/src/boundary.rs#L804) (`T__ref_into_mir`) and disambiguate addressed function-pointer wrappers (`ptr{N}`) from preserved entry names in [`mir2rs/src/emit.rs:318`](/mir2rs/src/emit.rs#L318).

4. **Verification (proven vs tested)**
   - **Proven:** nothing new (`rattle/mir2llvm_wide`'s 64-bit MIR remains proven; integer div/rem proven functionally, float conversions termination/panic-freedom only).
   - **SMT-validated (`mir2llvm-tv`):** existing 10 crates + new 128-bit/signed `bits.mir` cases.
   - **Tested only:** `mir2llvm` unit/refusal/`wide` IR attribute/linkage/symbol tests across `Target::ALL`, `mir2rs` collision regression tests, `ios.py` unit check, and `just ci`.

## Hosts

- linux - runs `mir2llvm`, `mir2llvm-tv`, and `just ci`
- macos - optional verification of `mir2llvm/tests/programs/ios.py`

## Related

- [Fix mir2llvm Node-API cross-target ABI, unified JS MaybeNan/f32 validation, and Go/Swift kept-borrow FFI bugs](/quest/m13/node-abi-and-js-floats.md) - sibling `mir2llvm` cross-target ABI work
