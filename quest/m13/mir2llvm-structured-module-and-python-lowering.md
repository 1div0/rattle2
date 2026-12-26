# [S] Replace mir2llvm's LLVM IR text-scanning in python.rs with structured module assembly

## Goal

Eliminate the last fragile LLVM IR text-rewriting and substring-scanning pass in [`mir2llvm`](/mir2llvm/Cargo.toml) ([`mir2llvm/src/python.rs`](/mir2llvm/src/python.rs)) by assembling module declarations, runtime helpers, and CPython host imports through structured symbol tables in [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs) and `mir2llvm/src/python.rs`, establishing a clean structured extension hook for direct native-module emitters (CPython, and incoming JNI/Node-API).

Non-goals: fixing Windows/ARM64 CPython ABI mismatches (owned by [`python-extension-cross-target-abi.md`](/quest/m13/python-extension-cross-target-abi.md)), replacing LLVM text emission in `mir2llvm/src/code.rs` with Inkwell/LLVM C API bindings, or modifying `mir2llvm-tv`'s independent IR parser.

Proven vs tested: Rattle proves 64-bit MIR; `mir2llvm-tv` SMT-validates `MIR -> -O0 LLVM IR` for internal functions; `crossing.rs`, `python.rs`, and structured module assembly are **tested** only.

## Plan

### Current fragile text-patching in `mir2llvm/src/python.rs`

- [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs) emits `declare ... @mir2llvm_py_*` lines into a flat `Module.text: String`, and then [`mir2llvm/src/python.rs`](/mir2llvm/src/python.rs) post-processes that string in `Extension::add` and `join()`:
  - Strips previously emitted declarations back out by scanning lines with `line.starts_with("declare ") && line.contains(&format!("@{PREFIX}"))`.
  - Detects whether helper IR was emitted or referenced via substring searches (`own.out.contains("@mir2llvm_py_type(")`, `known.filter(|it| ... !own.out.contains(&format!("@{it}(")))`).
  - Discovers required CPython host declarations by scanning generated IR text with `own.match_indices(&format!("@{name}"))` and checking existing declarations via `lines.any(|it| it.contains(&format!("@{name}(")))`.
  - Builds helper functions by `str::replace` over raw templates (`ITEMS.replace("SYMBOL", ...)`, `CLASS.replace("SIZE", ...)`, `DEALLOC.replace("END", ...)`).
- This is the final remaining LLVM IR text-rewriting pass called out in [`quest/m12/README.md`](/quest/m12/README.md), and will become a maintenance hazard as [`ffi-python-and-kotlin.md`](/quest/m13/ffi-python-and-kotlin.md) and [`ffi-node-and-react-native.md`](/quest/m13/ffi-node-and-react-native.md) add similar direct-host LLVM tables.

### Implementation

1. **Structured declarations and sections on `Module` ([`mir2llvm/src/lib.rs`](/mir2llvm/src/lib.rs), [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs)):**
   - Track external `declare` symbols in `Emitter` and `Module` inside a structured `declarations: BTreeMap<String, String>` keyed by exact symbol name, separate from `globals`, `definitions`, and debug metadata.
   - Allow `Module` extensions (`Extension::add`) to register internal definitions (removing matching keys from `declarations` directly by symbol name rather than scanning `module.text.lines()`) and insert host declarations into `declarations` by exact symbol key.
   - Render the final LLVM IR text once from the structured sections via `Module::render()` (keeping `Module::text` populated/compatible for `library.rs`, `mir2llvm-tv`, and tests).
2. **Typed helper and host-symbol tracking in [`mir2llvm/src/python.rs`](/mir2llvm/src/python.rs):**
   - Define a typed `PyHelper` enum (covering `OWN`, typed `Items(NumberKind)`, `Data`, `Type`, `Class`, `Dealloc`) with an explicit static dependency table mapping each helper and CPython table builder to the exact `Py*` host symbols it references.
   - Replace `ITEMS.replace` / `CLASS.replace` / `DEALLOC.replace` with formatted builder functions (`write_items`, `write_class`, `write_dealloc`) and validate unknown `mir2llvm_py_*` imports against `defined: BTreeSet<String>` rather than `own.out.contains(...)`.
   - Delete `join()`'s `line.starts_with("declare ")`, `own.out.contains(...)`, and `own.match_indices(...)` text scans entirely.

### Checks

- Run `mir2llvm` unit/integration tests (`translate`, `check`, `python`) and `snek-ffi` Python extension tests, confirming generated LLVM IR passes `opt -passes=verify` cleanly and produces identical behavior across `Abi3` and `Abi3t`.
- Add a negative test verifying that a `mir2llvm_py_*` symbol name appearing in a docstring/comment or substring of another symbol cannot falsely satisfy or trigger helper/host emission.
- Confirm `grep -n 'starts_with("declare\|match_indices\|out\.contains' mir2llvm/src/python.rs` returns zero matches.

## Related

- [Fix CPython extension ABI for Windows x64/ARM64 and ARM64 LLVM IR](/quest/m13/python-extension-cross-target-abi.md) - complementary `mir2llvm/src/python.rs` ABI fix; coordinate if both are active
- [Kotlin by snek ffi](/quest/m13/ffi-python-and-kotlin.md) - benefits from structured `Module` extension hooks
- [Node and React Native by snek ffi](/quest/m13/ffi-node-and-react-native.md) - benefits from structured `Module` extension hooks

## Hosts

- linux - runs `mir2llvm` and `snek-ffi-python` tests from committed/fetched MIR (`azure-arm`, `fedora`, or `desktop`)
- macos - optional check on `mini`
