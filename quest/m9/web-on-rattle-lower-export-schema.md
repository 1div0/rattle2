# [S] Move mir2llvm::web onto ExportSchema and remove hardcoded crate renames

## Goal

Move [`mir2llvm/src/web.rs`](/mir2llvm/src/web.rs) onto [`rattle-lower`](/rattle-lower)'s existing [`ExportSchema`](/rattle-lower/src/export.rs#L57) (`safe::prepare` and `ExportSchema.named`, already shared by `mir2rs` and [`snek-ffi/src/collect.rs`](/snek-ffi/src/collect.rs)) and delete the hardcoded repo-specific crate renames in [`mir2llvm/src/web.rs:208-210`](/mir2llvm/src/web.rs#L208-L210) (`slab_store::store::`, `kuic_varint::*`).

Non-goals: inventing a second shared schema beside `ExportSchema`, rewriting `mir2rs` or `snek-ffi/src/collect.rs`, changing generated web package TypeScript/JS signatures, or altering Rattle's MIR proofs.

## Plan

1. **Switch `mir2llvm::web` to `safe::prepare` / `ExportSchema.named`:**
   - Today `mir2rs` and `snek-ffi/src/collect.rs` both consume `rattle-lower`'s `ExportSchema` + `safe::{Named, Kind, Value, exact}`, while [`mir2llvm/src/web.rs`](/mir2llvm/src/web.rs) builds its own `ExportSchema` without running `safe::prepare` and re-derives opacity, visibility, copyability, and public module paths ad hoc.
   - Route `mir2llvm/src/web.rs` through `safe::prepare` / `ExportSchema.named` (keeping `web.rs`'s explicit 32-bit/`wasm32` capability refusals in place — refusing 64-bit-only atomics, threads, closures, and unsupported shapes by name).

2. **Delete hardcoded repo-specific renames in `mir2llvm/src/web.rs:208-210`:**
   - Remove `public_name`'s hardcoded `slab_store::store::` → `slab::store::` and `kuic_varint::{coding,varint}::` → `kuic_base::{coding,varint}::` string replacements, deriving exported module paths from `ExportSchema`'s canonical module/re-export metadata instead so external repositories never hit compiler-hardcoded crate names.

3. **Verification (proven vs validated vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged.
   - **Validated:** `mir2llvm-tv` continues validating all covered wasm32 crates with identical verdicts.
   - **Tested only:** Confirm existing `mir2llvm` web unit tests, `just llvm-web` (Node/Bun/Chromium replay + TypeScript declarations for `slab`, `kuic_base`, `moq_auth`, `moq_wire`, `moq_route`, `moq_track`, `qmux`), and `just ci` pass with unchanged exported JS/TS names.

## Related

- [Layout-match mir2rs enums and emit TRef<'a> views for Value structs](/quest/m9/mir2rs-borrowed-value-views.md) - extends `ExportSchema` / `rattle-lower::safe` exactness rules
- [Spike direct mir2llvm FFI trampolines over pre-proved ffi_runtime](/quest/m13/spike-direct-mir2llvm-ffi.md) - shares `ExportSchema` / `LoweredUnit` across FFI and web backends
