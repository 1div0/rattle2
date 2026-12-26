# [M] Unify snek-ffi Rattle-glue emission and emit public paths from mirtext

## Goal

Replace [`snek-ffi`](/snek-ffi/Cargo.toml)'s duplicated string-templated C and Python Rattle-glue writers ([`snek-ffi/src/rattle.rs`](/snek-ffi/src/rattle.rs), [`snek-ffi/src/rattle/functions.rs`](/snek-ffi/src/rattle/functions.rs), [`snek-ffi/src/rattle/python.rs`](/snek-ffi/src/rattle/python.rs)) with a single typed Rattle-glue IR whose `Invariants.antt` parametricity proofs are derived structurally from emitted items, and replace [`snek-ffi/src/rattle/names.rs`](/snek-ffi/src/rattle/names.rs)'s hand-rolled `.rt` lexer/re-export scraper (plus tempdir crate unpacking in [`snek/src/ffi.rs`](/snek/src/ffi.rs)) with canonical public paths emitted by [`rattle/mirtext`](/rattle/mirtext/src/interface.rt).

Non-goals: changing the generated C ABI or CPython runtime semantics, adding new FFI target languages (Kotlin is in [`ffi-python-and-kotlin.md`](/quest/m13/ffi-python-and-kotlin.md) and Node/React Native are in [`ffi-node-and-react-native.md`](/quest/m13/ffi-node-and-react-native.md)), or modifying `ffi_runtime`'s proven lock/handle model.

Proven vs tested: Rattle proves 64-bit MIR for the generated glue crates (`*_c`, `*_py`, and future `*_kt`/`*_node`); `snek-ffi`'s glue generator and `rattle/mirtext` metadata extraction are **tested** only (with Rattle's compiler rejecting any malformed generated `.rt` or missing `Invariants.antt` goal).

## Plan

### Current structural duplication and fragility

1. **String-assembled dual Rattle-glue writers (`Writer` vs `Glue`):**
   - [`snek-ffi/src/rattle.rs`](/snek-ffi/src/rattle.rs) defines `Writer` with a `for_python: bool` switch, while [`snek-ffi/src/rattle/python.rs`](/snek-ffi/src/rattle/python.rs) wraps `Writer` in a separate `Glue` struct that duplicates `Pass`/`Lender` borrow-reserve-undo-end lowering, `snek.toml` generation, `Invariants.antt`/`TACTIC` generation, and raw `format!(...)` Rattle source concatenation.
   - Parametricity proof obligations (`Invariants.antt`) are tracked imperatively via side-channel flags (`generics: BTreeSet<&'static str>`, `PACKED`, `NEARBY`, `has_kept`), which drifts easily from the actually emitted Rattle signatures and bodies — the root cause behind [issue #474](https://github.com/kixel-ai/rattle2/issues/474) (emitting unavailable parametricity goals for borrowed strings/byte slices).
   - Both Kotlin ([`ffi-python-and-kotlin.md`](/quest/m13/ffi-python-and-kotlin.md)) and Node ([`ffi-node-and-react-native.md`](/quest/m13/ffi-node-and-react-native.md)) are adding third and fourth direct Rattle-glue emitters over `ffi_runtime`; factoring the shared glue IR now avoids quadruplicating borrow/lending/invariant plumbing.
2. **Hand-rolled `.rt` token scraper in [`snek-ffi/src/rattle/names.rs`](/snek-ffi/src/rattle/names.rs):**
   - Because `rattle/mirtext` records only defining module paths (which may be private) and not `pub use` re-export paths, `snek-ffi/src/rattle/names.rs` implements a custom lexer (`tokens()`, `quoted()`) and BFS `mod`/`pub use` resolver that reads `.rt` files from disk, forcing [`snek/src/ffi.rs`](/snek/src/ffi.rs) to unpack bundled external crates into a tempdir on every `snek ffi` invocation.
   - Meanwhile [`rattle/mirtext/src/interface.rt`](/rattle/mirtext/src/interface.rt) already parses every module of the crate and its libraries using Rattle's real `syntax::parse_file` parser alongside the compiler's `resolve::Interface` ([`rattle/mirtext/src/checked.rt`](/rattle/mirtext/src/checked.rt)).

### Implementation

1. **Factor a shared typed Rattle-glue IR in `snek-ffi/src/rattle/`:**
   - Introduce typed glue-crate structures (`GlueCrate`, `GlueModule`, `GlueFn`, `BorrowPlan` / `ArgStage`, `LendStep`, `InvariantUse`) shared by C (`rattle/c.rs`), Python (`rattle/python.rs`), and future Kotlin/Node glue backends, removing `Writer::for_python` and centralizing `snek.toml`, `lib.rt`, `proofs/Invariants.antt`, and `proofs/Tactic.antt` emission.
   - Derive `Invariants.antt` strictly from a pure analysis pass over the constructed `GlueCrate` IR (inspecting which `ffi_runtime` generic invariant types actually appear in emitted functions/types), deleting manual `generics.insert(...)` and `has_kept` bookkeeping so unavailable or missing parametricity goals become structurally unrepresentable.
2. **Emit canonical public re-export paths from [`rattle/mirtext/src/interface.rt`](/rattle/mirtext/src/interface.rt) in `interface.public` (`SCHEMA_VERSION = 2`) and delete [`snek-ffi/src/rattle/names.rs`](/snek-ffi/src/rattle/names.rs):**
   - In `rattle/mirtext/src/interface.rt`, collect `pub use` items from Rattle's real `syntax` AST (no custom tokenizer) and resolve each exported function and type's shortest public re-export path into a typed `public: BTreeMap<String, String>` map on `rattle_ir::interface::Interface`.
   - Bump `SCHEMA_VERSION` from `1` to `2` in [`rattle/mirtext/src/main.rt`](/rattle/mirtext/src/main.rt) and [`rattle-ir/src/pkg.rs`](/rattle-ir/src/pkg.rs) (keeping `Whole.metadata` strictly diagnostic-only per `pkg.rs`'s invariant, rather than smuggling semantic data into `metadata`), and regenerate/upload `.rpkg.zst` bundles via `just mir --upload`.
   - Read public paths directly in `snek-ffi` from `rattle_ir::interface::Interface::public`, deleting [`snek-ffi/src/rattle/names.rs`](/snek-ffi/src/rattle/names.rs) and removing tempdir crate unpacking (`names()`) from [`snek/src/ffi.rs`](/snek/src/ffi.rs).

### Checks

- Add unit and golden tests in `snek-ffi` verifying C and Python glue outputs remain semantically equivalent (including borrowed `&str` / `&[u8]` cases from [#474](https://github.com/kixel-ai/rattle2/issues/474)) and that generated `Invariants.antt` matches every invariant required by Rattle.
- Re-prove `mirtext` and generated glue crates (`moq_wire_c`, `moq_wire_py`, `slab_c`, `slab_py`, `boundary_c`, `boundary_py`, `waits_c`, `waits_py`) with Rattle, upload updated `SCHEMA_VERSION = 2` bundles via `just mir --upload`, and verify differential parity against Rattle's interpreter via `snek-ffi` C and Python test suites.

## Related

- [Support generalized proven Kept borrows in C, C++, Go, and Swift bindings](/quest/m13/ffi-kept-borrows-c-family.md) - touches C Rattle-glue lending/borrowing
- [Kotlin by snek ffi](/quest/m13/ffi-python-and-kotlin.md) - next direct Rattle-glue backend over `ffi_runtime`
- [Node and React Native by snek ffi](/quest/m13/ffi-node-and-react-native.md) - direct Node-API Rattle-glue backend over `ffi_runtime`
- [Add .rt item spans to Whole.metadata and monomorphization chains to translator diagnostics](/quest/m13/spanned-translator-diagnostics.md) - coordinates any `mirtext` package schema changes
- [Issue #474: snek ffi emits unavailable parametricity goals for borrowed strings and byte slices](https://github.com/kixel-ai/rattle2/issues/474) - bug class eliminated structurally by deriving `Invariants.antt` from typed glue IR

## Hosts

- linux - required for `snek-ffi` suites and Rattle re-proving of `mirtext` + generated glue crates
- x86_64 - required for Rattle proofs and `just mir --upload` if `mirtext` changes
