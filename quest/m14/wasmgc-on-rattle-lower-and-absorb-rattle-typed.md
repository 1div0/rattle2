# [M] Migrate mir2wasmgc onto rattle-lower and absorb orphaned rattle-typed

## Goal

Converge [`mir2wasmgc`](/mir2wasmgc/Cargo.toml) onto [`rattle-lower`](/rattle-lower/Cargo.toml) (`ExportSchema`, `EffectTable`, and `LayoutTable`), absorb the surviving `mir2wasmgc`-specific analyses from the orphaned single-consumer crate [`rattle-typed`](/rattle-typed/Cargo.toml) directly into `mir2wasmgc`, delete `rattle-typed/` from the workspace, and remove the dead `mir2js`-era abstractions (`trait Unit` slot-slicing and JavaScript-string `Facts`) that no remaining backend needs.

Non-goals: collapsing `mir2wasmgc`'s pointer-graph polymorphism (`(Instance, Vars)`) into `MonoProgram`'s type-only monomorphization (WasmGC must still specialize per pointer layout), changing WasmGC runtime ABI or enum representation (owned by [`wasmgc-subtype-enums.md`](/quest/m14/wasmgc-subtype-enums.md) and [`wasmgc-zero-copy-diagnostics.md`](/quest/m14/wasmgc-zero-copy-diagnostics.md)), or retiring `is_pure` mode (handled separately in [`retire-wasmgc-pure-mode-and-slab-facade.md`](/quest/m14/retire-wasmgc-pure-mode-and-slab-facade.md)).

Proven vs tested: Rattle proves 64-bit MIR; `rattle-lower`, `mir2wasmgc`, and all generated WasmGC modules are **tested** only against Rattle's interpreter and JS/WasmGC engines.

## Plan

### Root cause of current duplication

- [`rattle-typed/Cargo.toml`](/rattle-typed/Cargo.toml) was extracted to share pointer-flow and value-fact passes between `mir2js` and `mir2wasmgc`. After `mir2js` was deleted, `mir2wasmgc` is its **sole consumer** in the workspace, yet `rattle-typed` still carries `mir2js`-specific abstractions that leak into `mir2wasmgc`:
  - [`rattle-typed/src/vars.rs`](/rattle-typed/src/vars.rs) defines a generic `trait Unit` with `const COUNTS_TELL: bool`, `fn slots()`, and `fn starts()`, plus prefix-splitting unification (`short_counts`) built exclusively for `mir2js`'s flat typed-array slot slicing. Its only implementation in [`mir2wasmgc/src/shape.rs`](/mir2wasmgc/src/shape.rs) hardcodes `COUNTS_TELL = true`, `slots() = 1`, and `starts() = (self == other)`.
  - [`rattle-typed/src/facts.rs`](/rattle-typed/src/facts.rs) tracks value provenance via JavaScript expression strings (`pub const ADDRESS: &str = "rs.ADDRESS"`, `is_plain()` checking `_`, `$`, `.`), forcing [`mir2wasmgc/src/ir.rs`](/mir2wasmgc/src/ir.rs) to carry `Val { name: String, code: Vec<Expr> }` solely to stringify WasmGC locals for `Facts`.
- Meanwhile [`mir2wasmgc/Cargo.toml`](/mir2wasmgc/Cargo.toml) does not depend on `rattle-lower` at all. As a result, [`mir2wasmgc/src/config.rs`](/mir2wasmgc/src/config.rs), [`mir2wasmgc/src/host.rs`](/mir2wasmgc/src/host.rs), [`mir2wasmgc/src/describe.rs`](/mir2wasmgc/src/describe.rs), [`mir2wasmgc/src/drops.rs`](/mir2wasmgc/src/drops.rs), and [`mir2wasmgc/src/emit.rs`](/mir2wasmgc/src/emit.rs) duplicate `ExportSchema`'s public-surface resolution and struct/enum structure extraction (`host::children`, `describe::Is`), `HEAP` allocator/hook checks (`HAS_KEPT`, `SKIP_VALID`), and raw-MIR destructor/effect traversal.

### Implementation

1. **Depend on `rattle-lower` in [`mir2wasmgc/Cargo.toml`](/mir2wasmgc/Cargo.toml):**
   - Replace `mir2wasmgc`'s duplicated surface resolution and aggregate description in [`mir2wasmgc/src/config.rs`](/mir2wasmgc/src/config.rs), [`mir2wasmgc/src/host.rs`](/mir2wasmgc/src/host.rs), and [`mir2wasmgc/src/describe.rs`](/mir2wasmgc/src/describe.rs) with `rattle_lower::export::ExportSchema` (`Structure`, `ExportedType`, `ExportedFunc`), keeping only the WasmGC-specific `Var`/pointer-graph overlay on top.
   - Reuse `rattle-lower`'s shared allocator/hook classification (`rattle_lower::mono::table` / `HeapOp`) and `EffectTable` / `LayoutTable` where `mir2wasmgc` lowers linear-memory types ([`mir2wasmgc/src/memory.rs`](/mir2wasmgc/src/memory.rs)) and elides free-only destructors ([`mir2wasmgc/src/drops.rs`](/mir2wasmgc/src/drops.rs)), deleting the duplicated `HEAP` dispatch and raw statement re-walks.
2. **Absorb surviving `rattle-typed` modules into `mir2wasmgc` and delete `rattle-typed/`:**
   - Move `flow`, `fold`, `instead`, `vars`, and `facts` from `rattle-typed/src/` into `mir2wasmgc/src/` (moving `rattle-typed/tests/` into `mir2wasmgc/tests/`), remove `rattle-typed` from root [`Cargo.toml`](/Cargo.toml) and [`quest.toml`](/quest.toml), and delete `rattle-typed/`.
   - In the absorbed `vars` module, delete `trait Unit` (`COUNTS_TELL`, `slots()`, `starts()`) and multi-slot prefix splitting (`short_counts`), operating directly on `mir2wasmgc`'s concrete pointer-graph node representation.
   - In the absorbed `facts` module and [`mir2wasmgc/src/ir.rs`](/mir2wasmgc/src/ir.rs) / [`mir2wasmgc/src/body.rs`](/mir2wasmgc/src/body.rs), replace JS string expressions (`ADDRESS = "rs.ADDRESS"`, `is_plain()`, `Val.name: String`) with a typed `FactKey` enum (e.g., `Local(usize)`, `Address`, or interned `ExprId`) so value provenance is structurally typed instead of string-matched.
3. **Coordination with [`rattle-ir-typed-invariants-and-ids.md`](/quest/m13/rattle-ir-typed-invariants-and-ids.md):**
   - If `rattle-ir-typed-invariants-and-ids.md` lands first, preserve its canonical `instead.rs` hashing, `GraphKey` in `vars.rs`, and dense-ID `Flow` verbatim when absorbing `rattle-typed` into `mir2wasmgc`.
   - If this quest lands first, update `rattle-ir-typed-invariants-and-ids.md`'s paths from `rattle-typed/` to `mir2wasmgc/`.

### Checks

- Verify `mir2wasmgc` compiles with no dependency on `rattle-typed` and `rattle-typed/` is gone from the workspace.
- Run the full `mir2wasmgc` unit, refusal, program, crate, and web test suites (`just ci` / `quest test`) comparing every translated export against Rattle's interpreter across the configured JS/WasmGC engines.
- Confirm `mir2wasmgc/src/body.rs` and `mir2wasmgc/src/ir.rs` no longer format local names into JS strings for `Facts`.

## Related

- [Replace pointer-identity maps and stringly MIR opcodes with typed IDs and enums](/quest/m13/rattle-ir-typed-invariants-and-ids.md) - also hardens `instead.rs`, `vars.rs`, and `flow.rs`
- [Migrate mir2rs onto rattle-ir's LoweredUnit and sever snek-ffi's mir2rs dependency](/quest/m13/mir2rs-on-rattle-ir.md) - parallel convergence of `mir2rs` onto `rattle-lower`
- [Retire mir2wasmgc pure-WasmGC mode, collapse 4-mode test matrix, and remove legacy slab facade rewrite](/quest/m14/retire-wasmgc-pure-mode-and-slab-facade.md) - complementary `mir2wasmgc` mode cleanup
- [Wrap and verify MoQ's proven cores for the web](/quest/m14/web-cores.md) - primary consumer of `mir2wasmgc`

## Hosts

- linux - runs `mir2wasmgc` tests against committed/fetched MIR without Rattle (`azure-arm`, `fedora`, or `desktop`)
- macos - optional engine parity check on `mini`
