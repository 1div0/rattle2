# [M] Spike direct mir2llvm FFI trampolines over pre-proved ffi_runtime

## Goal

Run a time-boxed spike proving whether `mir2llvm` can emit C and CPython FFI entrypoints directly from a crate's `LoweredUnit` plus [`rattle/ffi_runtime`](/rattle/ffi_runtime) MIR — with [`mir2llvm-tv`](/mir2llvm-tv) explicitly checking every precondition and linear-cleanup obligation that generated `.rt` glue crates currently discharge — without generating and re-proving per-language `.rt` glue crates (`slab_c`, `slab_py`, `slab_pyraw`), and deliver a concrete go/no-go decision before cutting over `snek-ffi` or revising [`VISION.md`](/VISION.md).

Non-goals: deleting [`snek-ffi/src/rattle/`](/snek-ffi/src/rattle) or the 37 existing glue crates in this spike, revising [`VISION.md`](/VISION.md) before empirical results are in, implementing Kotlin/Node/async `m18` bindings in the spike, or claiming Rattle MIR proofs over LLVM lowering, unproven trampoline code, or CPython's C ABI.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Spike direct `mir2llvm` trampolines over `ffi_runtime` + `mir2llvm-tv` on `slab` (C and CPython), explicitly accounting for every `ffi_runtime` generic/closure monomorphization and proof/linearity obligation moved out of Rattle, and revise [`VISION.md`](/VISION.md) only if the spike beats generated `.rt` glue crates on build speed, complexity, and verified safety (rejected: keeping generated `.rt` glue crates unquestioned despite 37 glue dirs, 100k+ generated `.rt` lines per library, 18–66 unproved `imports.axioms`, and AnTT's 3,000-function crate ceiling ahead of `m18`).

Spike plan (time-boxed, bounded to `slab`):

1. **Design where per-type `ffi_runtime` monomorphizations and closure bodies come from (no `.rt` source codegen):**
   - `rattle/ffi_runtime`'s operations are **not** a single monomorphic binary library today: they are generic over `T` and take closures supplied by generated glue (e.g., `lend_whole(&c_self.handle, |it| it.as_slice())` in `slab_c`, `Borrow::begin`, `Near::begin`, `ffi_free::free_with`).
   - Spike and compare the two clean ways to eliminate `.rt` generation without losing `ffi_runtime`'s proven state machine:
     - **Option A (type-erased proven `ffi_runtime` core):** factor `ffi_runtime`'s proven handle/borrow/exclusivity state machine behind a monomorphic proven core (`*mut u8` storage + drop/vtable function pointer, proven once in Rattle) called by thin per-export LLVM trampolines.
     - **Option B (direct MIR-level instantiation):** instantiate `ffi_runtime`'s generic MIR items for `slab`'s exported types directly in `rattle-lower`/`mir2llvm` (emitting the trivial field-projection/method-call wrapper inline without writing `.rt` files or running AnTT).
   - Pick the simpler/cleaner option for the `slab` C and CPython `abi3` prototypes (matching [`snek-ffi/src/header.rs`](/snek-ffi/src/header.rs) for `slab.h` and `slab`'s CPython API).

2. **Explicit inventory of proof & linearity obligations moved out of generated `.rt` glue (and how `mir2llvm-tv` checks them):**
   - Today Rattle's compiler and proof on `slab_c` discharge five concrete obligations that direct trampolines would otherwise take over unproven:
     1. **`Borrow::begin` / `Near::begin` `requires` preconditions** ([`rattle/ffi_runtime/src/cross.rt:152,314`](/rattle/ffi_runtime/src/cross.rt#L152)): verifying `specs.cross.IsSome` / `IsThere` (null/empty-view checks) before calling `begin`.
     2. **Linear use cleanup (`end()` / rollback) on every error path:** ensuring every reserved/borrowed handle is released if a subsequent argument reservation fails or returns early (preventing leaks and stuck exclusive locks).
     3. **Single-free / ownership transfer (`free_with` / `Owned`):** ensuring moved handles are cleared and never double-freed or used after move.
     4. **Target crate `requires` and value-validity guards:** checking null handles, enum tags, and slice pointers before entering `slab`'s proven MIR.
     5. **Callback / CPython refcount & exception invariants** (for `slab_py`, which today already relies on 66 unproved `imports.axioms` and has no separate panic-freedom theorem).
   - For the C prototype, test whether [`mir2llvm-tv`](/mir2llvm-tv) can symbolically verify obligations (1)–(4) directly on the emitted trampoline LLVM IR (refuting fault-injected bugs such as omitting the `is_none()` check before `Borrow::begin` or dropping an `end()` call on an error path). Document explicitly which obligations are **proven** (Rattle MIR of `slab` and `ffi_runtime`), **SMT-validated** (direct C trampolines before `opt`), and **tested only** (any obligation `mir2llvm-tv` cannot discharge, CPython tables/trampolines, `opt`/`llc`, C/Python callers).

3. **Test, benchmark, and record go/no-go decision:**
   - Run the existing `slab` C replay, misuse/handle-lifetime, and AddressSanitizer suites ([`snek-ffi/test.sh`](/snek-ffi/test.sh)) and `slab` Python replay + misuse suites against the direct-emitted shared libraries.
   - Measure and record in a spike note linked from [`quest/m13/README.md`](/quest/m13/README.md):
     - Edit-to-shared-lib CPU and wall time vs current `snek ffi` → `snek prove` → `snek c` (`slab_c` + `slab_py`).
     - Shared library code size and microbenchmark call latency (`swole`/bench) vs generated `.rt` glue.
     - Exact table of obligations (1)–(5): what stayed proven in Rattle, what moved to `mir2llvm-tv` SMT validation (with negative-control proof that bugs are caught), and any net trust-base delta.
     - Estimated LOC deleted (against the 7,670 lines in `snek-ffi/src/rattle/` + `snek/src/glue.rs` + 37 glue dirs) and impact on `m18`'s async `moq-ffi` vs AnTT's 3,000-function ceiling.
   - **Mandatory Go criteria** (required before any follow-up cutover quest or `VISION.md` update):
     - All `slab` C + Python replay, misuse, and ASan tests pass.
     - Every C obligation in (1)–(4) is either discharged by Rattle's proof of the factored `ffi_runtime` or caught by `mir2llvm-tv` with fault-injected negative controls (zero silently unproven `Borrow::begin` / `end()` / `free_with` holes).
     - Edit-to-shared-lib build latency drops by ≥5×, and runtime call latency stays within 5% of generated `.rt` glue.

## Related

- [Validate C Binding (crossing.rs) and web (web.rs) export shims in mir2llvm-tv](/quest/m12/mir2llvm-tv-crossing-and-web-shims.md) - establishes `mir2llvm-tv` validation patterns for boundary shims
- [Move mir2llvm::web onto ExportSchema and replace hardcoded JS crate renames](/quest/m9/web-on-rattle-lower-export-schema.md) - shares `ExportSchema` / `LoweredUnit` across FFI and web backends
- [Link foreign Rust staticlib drivers behind Rattle FFI facades in snek ffi](/quest/m18/ffi-foreign-drivers.md) - major `m18` consumer that benefits if generated glue crates are eliminated
- [Add proven async task runtime and C/C++ async handles in snek ffi](/quest/m18/ffi-async-runtime-and-c-cpp.md) - `m18` async runtime contract whose downstream per-language async codegen quests (`ffi-async-python-and-fork.md`, `ffi-async-go-and-swift.md`, `ffi-async-kotlin-and-node.md`) wait on this spike's glue decision

## Hosts

- linux - runs `mir2llvm-tv`, ASan C/Python suites, and `just ci`
