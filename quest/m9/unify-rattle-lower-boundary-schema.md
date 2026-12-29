# [M] Unify safe boundary type classification in rattle-lower across mir2rs, snek-ffi, and web

## Goal

Eliminate the four-way ABI/type-classification drift across [`rattle-lower/src/safe.rs`](/rattle-lower/src/safe.rs), [`mir2rs/src/boundary.rs`](/mir2rs/src/boundary.rs), [`snek-ffi/src/collect.rs`](/snek-ffi/src/collect.rs), and [`mir2llvm/src/web.rs`](/mir2llvm/src/web.rs) by introducing a single shared `BoundarySchema` in [`rattle-lower`](/rattle-lower) that classifies exported types, ownership/borrow modes, visibility, and module paths once for all backends.

Non-goals: forcing identical target capabilities across every language (e.g., C still refuses closures and >8-byte opaque `Copy` alignment, and `wasm32` still refuses 64-bit-only atomics/threads — each backend keeps an explicit, small target capability filter), changing generated C/Rust/Web public signatures in this refactor, or altering Rattle's MIR proofs.

## Plan

1. **Extract a shared `BoundarySchema` in `rattle-lower`:**
   - Audit the duplicated classification logic across [`rattle-lower/src/safe.rs`](/rattle-lower/src/safe.rs) (1,187 lines), [`rattle-lower/src/export.rs`](/rattle-lower/src/export.rs) (800 lines), [`snek-ffi/src/collect.rs`](/snek-ffi/src/collect.rs) (1,453 lines), and [`mir2llvm/src/web.rs`](/mir2llvm/src/web.rs) (786 lines):
     - Value vs Opaque classification, `exact` layout eligibility, `Copy`/`Eq`/`Hash`/`Debug` trait derivation, borrowed-lifetime (`Kept`/lender) tracking, slice/text/container shapes, and canonical module/export path resolution.
   - Replace the hardcoded repo-specific crate renames in [`mir2llvm/src/web.rs:208-210`](/mir2llvm/src/web.rs#L208-L210) (`slab_store::store::` → `slab::store::`, `kuic_varint::` → `kuic_base::`) with `rattle-lower`'s canonical export-module mapping (already used by `mir2rs` and `snek-ffi`).
   - Support shared zero-copy safe-ABI shapes (`&[T; N]`, scalar `&mut`, `NonZero`, `Range`) uniformly in `BoundarySchema` so each backend opts in cleanly rather than duplicating ad-hoc `Surface` matchers.

2. **Rewire `snek-ffi` and `mir2llvm::web` onto `BoundarySchema`:**
   - Slim [`snek-ffi/src/collect.rs`](/snek-ffi/src/collect.rs) down to mapping `BoundarySchema` items onto `snek-ffi::ir::Api` plus C/Python/Kotlin/Node-specific capability refusals (refusing unsupported constructs by name).
   - Slim [`mir2llvm/src/web.rs`](/mir2llvm/src/web.rs) down to mapping `BoundarySchema` items onto `web::Description` plus 32-bit/`wasm32` capability refusals.
   - Keep `mir2rs` reading the same `BoundarySchema` so all three backends agree on type visibility, opacity, exactness, and module paths.

3. **Verification (proven vs validated vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged.
   - **Validated:** `mir2llvm-tv` continues validating all covered crates with identical verdicts.
   - **Tested only:** Verify `snek-ffi` committed surfaces (`snek-ffi/surface/*`, `api.json` locks), `mir2rs/tests/refuse.rs`, `mir2llvm` web package snapshots (`just llvm-web`), and `just ci` pass with zero unintended ABI regressions, plus add cross-backend schema consistency unit tests in `rattle-lower`.

## Related

- [Layout-match Option/enum Value structs and emit TRef<'a> views in mir2rs](/quest/m9/mir2rs-borrowed-value-views.md) - extends `rattle-lower`'s `exact` and borrowed-view classification
- [Spike direct mir2llvm FFI trampolines over pre-proved ffi_runtime](/quest/m13/spike-direct-mir2llvm-ffi.md) - benefits directly from a single `BoundarySchema` feeding `mir2llvm`
