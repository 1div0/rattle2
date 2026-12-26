# [S] Collapse rattle-ir's duplicate MIR wire/text codecs and double-pass JSON decode

## Goal

Eliminate redundant MIR AST traversal, double-pass JSON deserialization, and duplicated MIR validation in [`rattle-ir`](/rattle-ir/Cargo.toml) by:
1. Validating `schema_version` in a single deserialization pass in [`rattle-ir/src/pkg.rs`](/rattle-ir/src/pkg.rs) instead of deserializing the entire `.rpkg` JSON twice.
2. Moving the text-MIR pretty-printer ([`rattle-ir/src/pkg/text.rs`](/rattle-ir/src/pkg/text.rs)) from `wire::Item` onto the canonical [`rattle_ir::syntax::Program`](/rattle-ir/src/syntax.rs) IR so there is one canonical AST printer and in-memory `Program` values can be formatted directly without JSON round-trips.
3. Consolidating MIR invariant validation duplicated between [`rattle-ir/src/pkg/decode.rs`](/rattle-ir/src/pkg/decode.rs) and [`rattle-ir/src/parse.rs`](/rattle-ir/src/parse.rs) into shared checked constructors on `rattle_ir::syntax`.

Non-goals: removing the human-readable text MIR parser (`rattle_ir::parse::parse`, used extensively by translator unit tests and `mir2llvm-tv` fixtures), changing the `.rpkg.zst` JSON wire schema (`SCHEMA_VERSION` remains `1`), or changing `syntax.rs` opcodes/IDs already owned by [`rattle-ir-typed-invariants-and-ids.md`](/quest/m13/rattle-ir-typed-invariants-and-ids.md).

Proven vs tested: Rattle proves 64-bit MIR; `rattle-ir`'s codecs and printers are **tested** only.

## Plan

### Current duplication in `rattle-ir`

- **Double JSON parse ([`rattle-ir/src/pkg.rs`](/rattle-ir/src/pkg.rs)):** `parse()` calls `deserialize::<Version>(json)` (scanning the whole JSON object to read `schema_version`) and then calls `deserialize::<Whole>(json)` (or `Bare`) a second time from scratch on every package read.
- **Separate `wire::Item` printer ([`rattle-ir/src/pkg/text.rs`](/rattle-ir/src/pkg/text.rs)):** `pkg::text()` prints directly from `wire::Item` rather than `syntax::Program`, maintaining a parallel AST walker over `wire::*` and preventing `rattle-lower`, `mir2llvm-tv`, or `snek` from formatting an already-decoded `syntax::Program` to text MIR.
- **Duplicate validation between [`rattle-ir/src/pkg/decode.rs`](/rattle-ir/src/pkg/decode.rs) and [`rattle-ir/src/parse.rs`](/rattle-ir/src/parse.rs):** Both independently check field-order permutations (`Repr::orders`), hex constant bit decoding, `Hint`/`Mask`/`MulAdd` mode constraints, and coroutine refusal, creating drift risk whenever a new MIR construct lands.

### Implementation

1. **Single-pass `schema_version` validation in [`rattle-ir/src/pkg.rs`](/rattle-ir/src/pkg.rs):**
   - Implement a custom `serde::de::Visitor` for `Whole` and `Bare` that validates `schema_version == SCHEMA_VERSION` as soon as the `schema_version` key is visited (which `mirtext` emits first in sorted key order) and immediately returns the version-mismatch error without scanning `program` or deserializing `json` twice.
   - Preserve exact error messages for schema mismatch and malformed packages.
2. **Repoint [`rattle-ir/src/pkg/text.rs`](/rattle-ir/src/pkg/text.rs) onto `syntax::Program`:**
   - Expose `rattle_ir::syntax::Program::to_text(&self)` and `Program::to_text_for(&self, functions: &[String])`, have `pkg::text` delegate through `decode::program` into those methods, and delete the `wire::*`-specific formatting walker.
   - Verify round-trip parity: `parse(&pkg::text(&json, &[]))` produces the identical `syntax::Program` as `pkg::program(&json)` (already tested in [`rattle-ir/tests/pkg.rs`](/rattle-ir/tests/pkg.rs)).
3. **Unify MIR validation in [`rattle-ir/src/syntax.rs`](/rattle-ir/src/syntax.rs):**
   - Extract shared checked constructors/validators on `syntax` types (constant bit parsing, field-order permutation validation, `MulAdd`/`Mask`/`Hint` validation, and unsupported-construct refusal) and call them from both [`rattle-ir/src/pkg/decode.rs`](/rattle-ir/src/pkg/decode.rs) and [`rattle-ir/src/parse.rs`](/rattle-ir/src/parse.rs).
   - Keep `wire.rs` strictly as thin zero-copy serde transport structs so JSON schema errors stay clear and localized.

### Checks

- Run `rattle-ir` unit and round-trip tests ([`rattle-ir/tests/pkg.rs`](/rattle-ir/tests/pkg.rs), [`rattle-ir/tests/types.rs`](/rattle-ir/tests/types.rs), [`rattle-ir/tests/join.rs`](/rattle-ir/tests/join.rs)), adding a test confirming wrong `schema_version` fails fast even when trailing `program` items have an unknown future shape.
- Run `just ci` / `quest test` covering `rattle-ir`, `rattle-lower`, `mir2rs`, `mir2llvm`, `mir2llvm-tv`, `mir2wasmgc`, and `snek` (`snek inspect`).

## Related

- [Replace pointer-identity maps and stringly MIR opcodes with typed IDs and enums](/quest/m13/rattle-ir-typed-invariants-and-ids.md) - orthogonal typing of `syntax.rs` opcodes and dense IDs
- [Add .rt item spans to Whole.metadata and monomorphization chains to translator diagnostics](/quest/m13/spanned-translator-diagnostics.md) - also reads `Whole.metadata` in `rattle-ir/src/pkg.rs`

## Hosts

- linux - runs `rattle-ir` and downstream translator tests without Rattle (`azure-arm`, `fedora`, or `desktop`)
