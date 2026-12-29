# [S] Inline SIMD wrappers and lower scalar splat shifts directly in mir2rs

## Goal

Fix the 4–5× wasm32 SIMD shift regression reported in [#574](https://github.com/kixel-ai/snek/issues/574) (seen in `moq-dev/kodecs#713` `kodecs-yuv`, where 1080p RGBA-to-I420 dropped from 480–490 fps to 84–119 fps) by marking thin generated SIMD operator wrappers `#[inline(always)]` and lowering constant/splat shifts directly to `simd::shift_scalar` in [`mir2rs`](/mir2rs) without per-lane amount scanning.

Non-goals: rewriting `mir2llvm`'s SIMD backend (which already emits LLVM vector shifts directly), changing Rattle's `Simd` surface semantics, or claiming MIR proofs over `rustc`/LLVM codegen.

## Plan

1. **Always-inline thin SIMD wrappers in `mir2rs`:**
   - Ensure generated `mir2rs` SIMD operator wrappers whose body delegates to one [`mir2rs-rt/src/simd.rs`](/mir2rs-rt/src/simd.rs) call emit `#[inline(always)]` (not `#[inline]`), preventing LLVM's inlining threshold from turning 16-lane `u16x16 >> splat(8)` operations into out-of-line calls on unrelated edits in surrounding functions.

2. **Direct scalar/splat shift lowering in `mir2rs/src/body.rs`:**
   - Recognize MIR vector shifts whose shift-amount operand is a `splat` (or compile-time constant vector with uniform lanes) and emit [`simd::shift_scalar`](/mir2rs-rt/src/simd.rs#L1357) directly instead of generic `simd::shift` (which builds a lane array and relies on LLVM folding `amounts.iter().all(...)` away).
   - Keep generic per-lane `simd::shift` for truly variable per-lane shift vectors, preserving identical modulo-lane-width semantics on x86-64 (SSE2/AVX2), AArch64 (NEON), wasm32 (`+simd128`), and `--cfg mir2rs_scalar`.

3. **Verification (proven vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged.
   - **Tested only:** Add regression tests in [`mir2rs/tests/`](/mir2rs/tests) and [`mir2rs-rt/src/test/simd.rs`](/mir2rs-rt/src/test/simd.rs) covering 16-lane `u16x16`/`i16x16` and `u8x16`/`u32x8` constant, splat, and variable shifts against Rattle's interpreter, plus a wasm32 `+simd128` codegen check (inspecting emitted `.wasm` / disassembly or `wasm-objdump`) confirming zero out-of-line `simd::shift` calls for `u16x16 >> splat(8)` in a kernel-sized function, and run `just ci` + Miri.

## Closes

- [mir2rs: 16-lane SIMD shifts are sometimes left as calls, which is 4-5x slower on wasm](https://github.com/kixel-ai/snek/issues/574) - fixes the inlining cliff and direct splat-shift lowering

## Related

- [Layout-match Option/enum Value structs and emit TRef<'a> views in mir2rs](/quest/m9/mir2rs-borrowed-value-views.md) - sibling `mir2rs` downstream ergonomics quest
