# [M] Validate C Binding (crossing.rs) and web (web.rs) export shims in mir2llvm-tv

## Goal

Close the highest bug-density unvalidated gap in `mir2llvm` by extending [`mir2llvm-tv`](/mir2llvm-tv) to symbolically validate the LLVM IR shims emitted for:

1. **C `Binding` exports and imports ([`mir2llvm/src/crossing.rs`](/mir2llvm/src/crossing.rs#L834), [`abi.rs`](/mir2llvm/src/abi.rs), [`entering.rs`](/mir2llvm/src/entering.rs)):** validate generated C-ABI wrappers (System V, Win64, AAPCS64 struct packing/`sret`/copy pointers, scalar `signext`/`zeroext`, slice null+nonzero-length `mir2llvm_abort` guards, lent pointers/borrows, and `values` byte copies) against the crate's `Binding` + `Interface` + `MIR`, plus all reachable internal functions (including `ffi_runtime` via [`rattle/slab_c`](/rattle/slab_c/snek.toml)).
2. **Web (`snek js`) export shims and layout metadata ([`mir2llvm/src/web.rs`](/mir2llvm/src/web.rs)):** validate every exported JS wrapper function against MIR on `wasm32` AND independently cross-check every `size`, `align`, `word`, field offset, and variant tag in `web::Description` against `mir2llvm-tv`'s own 32-bit [`Layouts`](/mir2llvm-tv/src/layout.rs) calculator.

Non-goals: validating static CPython ([`python.rs`](/mir2llvm/src/python.rs)) or Node-API ([`node.rs`](/mir2llvm/src/node.rs)) registration tables (thin trampolines over proven Rattle, tested-only), validating [`web.mjs`](/mir2llvm/web.mjs) JavaScript code, or replacing the existing 400-signature `clang` platform ABI tests (which validate `abi.rs` against `clang`'s actual platform calling convention).

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Validate `crossing.rs` (`Binding` C exports/imports + guards) and `web.rs` (JS export shims + `Description` layout metadata) in `mir2llvm-tv`, leaving `python.rs`/`node.rs` static tables tested-only (rejected: validating `web.rs` only; expanding scope to CPython/Node tables; leaving all boundary shims unvalidated).
- ✅ Keep CI cheap by validating representative C-binding crates (`c_abi_models`, `slab_c`) and web packages (`moq_auth`, `boundary`, `moq_wire`) in `[tests.mir2llvm-tv]` without duplicating full crate bodies already checked under plain exports.

Implementation steps:

1. **Independent `Binding` / C-ABI wrapper validator (`mir2llvm-tv`):**
   - Extend [`mir2llvm-tv/src/llvm.rs`](/mir2llvm-tv/src/llvm.rs) to parse the exact LLVM parameter/return attributes emitted by `crossing.rs`/`abi.rs` (`sret([N x i8])`, `align N`, `alignstack(8)`, `byval`, `zeroext`, `signext`, external C import declarations from `[c.imports]`). Refuse unrecognized attributes by name.
   - Implement an independent C-crossing checker in `mir2llvm-tv` (without importing `mir2llvm/src/abi.rs` or `crossing.rs`) that checks each `[c.exports]` wrapper against the crate's `Interface`, `Binding`, and MIR signature:
     - **Slice/borrow and variant entry guards:** prove via SMT that (a) a null slice pointer with nonzero length always branches to `mir2llvm_abort` before calling the internal `fastcc` function, (b) a null slice pointer with zero length substitutes `inttoptr (i64 align to ptr)` without aborting ([`mir2llvm/src/crossing.rs:906-914`](/mir2llvm/src/crossing.rs#L906-L914)), (c) valid non-null slices pass through untouched (alignment of non-null C pointers/slices is the C caller's contract, not a runtime check), and (d) invalid enum tags in entering parameters abort via `check_variants`.
     - **Value marshaling:** prove that struct/aggregate register parts, `sret` buffers, `values` byte arrays, `Option`/enum tags, and lent pointer/borrow temporaries pass identical bytes to the internal `fastcc` callee and return identical bytes to the C caller.
     - **C imports (`[c.imports]`):** verify each import shim converts internal `fastcc` arguments to the declared external C signature and returns the result faithfully.
   - Validate [`rattle/c_abi_models`](/rattle/c_abi_models/snek.toml) and [`rattle/slab_c`](/rattle/slab_c/snek.toml) (which exercises `handles`, `pointers`, `borrows`, `[c.values]`, and pulls in `ffi_runtime`), checking all reachable internal functions as well.

2. **Web (`web::emit`) wrapper & `Description` metadata validator (`mir2llvm-tv`):**
   - Add a `web` subject mode in [`mir2llvm-tv/src/subject.rs`](/mir2llvm-tv/src/subject.rs) calling `mir2llvm::web::emit`:
     - Validate every emitted wasm32 export wrapper against its MIR target (scalar/bool pass-through, lent slice `(ptr, len)` construction + 4-byte `usize`/`isize` element stride, `sret` output pointer, and drop/allocator entrypoints).
     - Independently verify every `web::Description` entry (`Layout { size, align, word }`, struct/enum field offsets, variant tags, and `Memory { linear }` strides) against `mir2llvm-tv`'s own 32-bit `Layouts` calculator (failing loud on any mismatch).
   - Add `moq_auth`, `boundary`, and `moq_wire` web packages to the gate (sharing solver deduplication so incremental CI cost stays ~2–3s).

3. **Negative controls & documentation:**
   - Add fault-injected negative controls in [`mir2llvm-tv/tests/`](/mir2llvm-tv/tests) confirming `mir2llvm-tv` catches:
     - Bypassing the null+nonzero-length slice abort guard in `crossing.rs`.
     - Dropping or flipping `signext`/`zeroext` on a narrow C scalar.
     - Mispacking an aggregate field or `sret` byte offset in a C wrapper.
     - A wrong field offset, tag value, or 64-bit `usize` stride in `web::Description` or a `web.rs` export shim.
   - Update [`docs/mir2llvm.md`](/docs/mir2llvm.md#each-function-against-its-mir) and [`docs/snek-ffi.md`](/docs/snek-ffi.md) to state precisely what is now SMT-validated (C `Binding` and web export wrappers + `web::Description` layouts before `opt`) vs still tested only (`clang` C-ABI agreement, `python.rs`/`node.rs`, `web.mjs`, `opt`/`llc`/`wasm-opt`).

## Related

- [Validate 64-bit targets, feature-gated SIMD IR, and units.rs splitting in mir2llvm-tv](/quest/m12/mir2llvm-tv-arm64-features-and-units.md) - sibling `m12` quest extending target triples and scalar-extension rules
- [Expand mir2llvm-tv shipping crate coverage and add optional snek tv CLI](/quest/m12/mir2llvm-tv-shipping-coverage-and-snek-tv.md) - sibling `m12` quest exposing `snek tv` for external crates

## Hosts

- linux - runs `mir2llvm-tv` (`nix develop .#tv` with Z3 and Bitwuzla) and `just ci`
