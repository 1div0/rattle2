# [S] Retire mir2wasmgc pure-WasmGC mode, collapse 4-mode test matrix, and remove legacy slab facade rewrite

## Goal

Make hybrid split-memory WasmGC the single structural compilation mode of [`mir2wasmgc`](/mir2wasmgc/Cargo.toml) by deleting `Options::is_pure`, `Emitter::is_hybrid`, `host::arrays()`, and pure-WasmGC branches across the backend; collapsing the 4-way `KINDS` test matrix in [`mir2wasmgc/tests/run/mod.rs`](/mir2wasmgc/tests/run/mod.rs) to a single hybrid-optimized mode (with targeted differential testing for [`mir2wasmgc/src/drops.rs`](/mir2wasmgc/src/drops.rs)); and removing the hardcoded `slab_store::store::` -> `slab::store::` facade rewrite in [`mir2wasmgc/src/config.rs`](/mir2wasmgc/src/config.rs).

Non-goals: removing `[js]` from [`rattle/collections/snek.toml`](/rattle/collections/snek.toml) (which legitimately needs recorded `calls.txt` and MIR without a `generated/` Rust crate), modifying linear-memory region ABI or `RegionPool` (owned by [`wasmgc-zero-copy-diagnostics.md`](/quest/m14/wasmgc-zero-copy-diagnostics.md) and [`wasmgc-region-stride-and-abi-contract.md`](/quest/m14/wasmgc-region-stride-and-abi-contract.md)), or changing `mir2wasmgc`'s pointer-graph analysis (handled in [`wasmgc-on-rattle-lower-and-absorb-rattle-typed.md`](/quest/m14/wasmgc-on-rattle-lower-and-absorb-rattle-typed.md)).

Proven vs tested: Rattle proves 64-bit MIR; `mir2wasmgc` and its JS/WasmGC host harness are **tested** only against Rattle's interpreter.

## Plan

### Current dead mode and legacy workarounds

- [`quest/m14/README.md`](/quest/m14/README.md) settled hybrid split-memory WasmGC as the sole web backend (linear memory is required for zero-copy `Region` / WebCodecs buffers), and `snek js` ([`mir2wasmgc/src/config.rs`](/mir2wasmgc/src/config.rs)) always hardcodes `is_pure: false, is_optimized: true`.
- Despite that, `mir2wasmgc` still maintains a complete second pure-WasmGC codegen path (`Options::is_pure`, `Emitter::is_hybrid`, `host::arrays()` emitting `$new_u8`/`$set_u8`/`$get_u8`, conditional memory/import sections in [`mir2wasmgc/src/module.rs`](/mir2wasmgc/src/module.rs) and [`mir2wasmgc/src/config.rs`](/mir2wasmgc/src/config.rs)), and [`mir2wasmgc/tests/run/mod.rs`](/mir2wasmgc/tests/run/mod.rs) runs every test across a 4-way Cartesian product `KINDS: [Options; 4]` (`is_pure × is_optimized`).
- [`mir2wasmgc/src/config.rs`](/mir2wasmgc/src/config.rs) (`public_path`) hardcodes a one-off crate-split string rewrite (`slab_store::store::` -> `slab::store::`) left over from splitting `slab_store` out of `slab`.

### Implementation

1. **Delete pure-WasmGC mode (`is_pure` / `is_hybrid`):**
   - Remove `Options::is_pure` from [`mir2wasmgc/src/config.rs`](/mir2wasmgc/src/config.rs), remove `Emitter::is_hybrid` from [`mir2wasmgc/src/emit.rs`](/mir2wasmgc/src/emit.rs), delete `host::arrays()` from [`mir2wasmgc/src/host.rs`](/mir2wasmgc/src/host.rs), simplify [`mir2wasmgc/src/memory.rs`](/mir2wasmgc/src/memory.rs), [`mir2wasmgc/src/module.rs`](/mir2wasmgc/src/module.rs), and [`mir2wasmgc/examples/translate.rs`](/mir2wasmgc/examples/translate.rs), and delete pure-only branches in `mir2wasmgc/tests/`.
2. **Collapse `KINDS` in [`mir2wasmgc/tests/run/mod.rs`](/mir2wasmgc/tests/run/mod.rs) from 4 modes to 1:**
   - Remove both `is_pure: true` entries and the redundant full-suite `is_optimized: false` sweep from `KINDS`, running full integration suites in the single shipping hybrid-optimized mode (`is_optimized: true`).
   - Keep `is_optimized: false` strictly as a targeted differential test exercising [`mir2wasmgc/src/drops.rs`](/mir2wasmgc/src/drops.rs) (verifying elided vs unelided free-only destructors agree on representative allocation/drop programs without doubling every crate and web suite across all JS engines).
3. **Remove hardcoded `slab_store` rewrite in [`mir2wasmgc/src/config.rs`](/mir2wasmgc/src/config.rs):**
   - Delete `public_path()`'s hardcoded `slab_store::store::` -> `slab::store::` special case by exposing `slab`'s public facade items cleanly through `slab`'s own manifest/export declarations (coordinating with [`unify-ffi-rattle-glue-and-emit-public-paths.md`](/quest/m13/unify-ffi-rattle-glue-and-emit-public-paths.md) so public re-export paths come from `mirtext`, not crate-name hacks in a backend).

### Checks

- Run the full `mir2wasmgc` test suite (`programs`, `crates`, `web`, `refuse`) plus the targeted `drops.rs` elision-vs-unelided differential test across all configured JS engines.
- Confirm `grep -rn 'is_pure\|is_hybrid\|slab_store::store::' mir2wasmgc/` returns zero matches.

## Related

- [Migrate mir2wasmgc onto rattle-lower and absorb orphaned rattle-typed](/quest/m14/wasmgc-on-rattle-lower-and-absorb-rattle-typed.md) - complementary `mir2wasmgc` simplification
- [Unify snek-ffi Rattle-glue emission and emit public paths from mirtext](/quest/m13/unify-ffi-rattle-glue-and-emit-public-paths.md) - provides canonical public re-export paths from `mirtext`
- [Wrap and verify MoQ's proven cores for the web](/quest/m14/web-cores.md) - main `mir2wasmgc` deliverable

## Hosts

- linux - runs `mir2wasmgc` suites against committed/fetched MIR (`azure-arm`, `fedora`, or `desktop`)
