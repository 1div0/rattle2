# [M] Layout-match Option/enum Value structs and emit TRef<'a> views in mir2rs

## Goal

Close [#629](https://github.com/kixel-ai/snek/issues/629) (blocking `moq-dev/kodecs#745` `kodecs-h265` from keeping `Parser`'s `Sps`/`Pps` storage in native Rattle) so [`mir2rs`](/mir2rs) supports zero-copy borrowed lookups and `&self` methods on exported `Kind::Value` structs containing `Option`, `enum`, or `Vec` fields:

1. **Layout-match `Option` and data-carrying `enum` fields** so `Vec`-free `Value` structs become `exact` and return plain `&T` (and `Option<&T>`) directly with zero conversion.
2. **Emit zero-copy `#[repr(transparent)]` borrowed view types (`TRef<'a>`)** with field getters (returning scalars, `&[E]`/`&str`, nested `FieldRef<'a>`, and explicit `.to_owned()`) for `Value` structs containing `Vec`/non-exact fields, allowing `&self` methods and borrowed returns (`Option<SpsRef<'_>>`) without hidden full-struct deep clones.

Non-goals: adding hidden recursive `Vec` cloning on `&T` returns, supporting `&mut T` returns to non-exact `Value` structs, or extending Rattle's MIR proof beyond the MIR boundary.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Do both: layout-match `Option`/enum fields so `Vec`-free `Value` structs return plain `&T` directly, AND emit zero-copy `#[repr(transparent)]` `TRef<'a>` borrowed views (with field getters + explicit `.to_owned()`) for `Value` structs containing `Vec` (rejected: always emitting `TRef<'a>` proxies for all non-exact `Value` structs; keeping structs containing `Vec` disallowed for borrowed returns).

Implementation steps:

1. **Layout-verified `Option` and `enum` exactness (`rattle-lower` + `mir2rs`):**
   - Extend `exact()` in [`rattle-lower/src/safe.rs:110-127`](/rattle-lower/src/safe.rs#L110-L127) and layout emission in [`mir2rs/src/boundary.rs`](/mir2rs/src/boundary.rs) so exported `Option<T>` and MIR data-carrying enums whose payloads are `exact` (and whose tag/niche/field offsets match Rust's `#[repr(C, u8)]` / `#[repr(C, i32)]` layout on all three target layouts: 64-bit, 32-bit 4-byte-aligned i686, and 32-bit 8-byte-aligned wasm32/armv7, plus big-endian) are recognized as `exact` (with compile-time `const` size/align/offset assertions emitted in the generated Rust so any layout mismatch fails to compile rather than causing UB).
   - Enable returning plain `&T` / `Option<&T>` and `&self` methods directly for `Value` structs whose fields are recursively `exact` (including `Option`/enums without `Vec`).

2. **Zero-copy `TRef<'a>` borrowed view types for `Value` structs with `Vec`:**
   - When an exported function returns `&T` / `Option<&T>` (or takes `&self` on a `Value` struct containing `Vec`/non-exact fields, currently rejected in [`mir2rs/src/surface.rs:409-421`](/mir2rs/src/surface.rs#L409-L421) and [`mir2rs/src/boundary.rs:271-278`](/mir2rs/src/boundary.rs#L271-L278)), emit a `#[repr(transparent)]` `Copy` view wrapper `TRef<'a>(&'a mir::T)` (preserving borrow lifetime `'a` against the lender):
     - Expose field getter methods (plain values by copy, `exact` fields by `&F`, `Vec<E>` of exact `E` as `&'a [E]`, `String` as `&'a str`, nested non-exact structs as `FRef<'a>`, `Option<F>` as `Option<...>`).
     - Expose explicit `.to_owned(&self) -> T` (using the existing `from_mir` converter) so costly deep conversions stay explicit per `AGENTS.md`.
     - Allow exported `&self` methods on `T` to be called on `TRef<'a>` directly with zero conversion (passing the underlying `*const mir::T` pointer straight into MIR).
   - Refuse any mutable `&mut T` return or aliasing hazard by name, preserving `mir2rs`'s fail-loud rule.

3. **Verification (proven vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged.
   - **Tested only:**
     - Add boundary test cases (in [`rattle/boundary`](/rattle/boundary) or `mir2rs/tests/`) covering: (a) `Option<&S>` where `S` has `Option`/data-enum fields (plain `&S` return), (b) `Option<VRef<'_>>` where `V` contains `Vec<u8>` / `Vec<Nested>` + `&self` methods called on `VRef<'_>` without cloning, (c) negative refusal tests in [`mir2rs/tests/refuse.rs`](/mir2rs/tests/refuse.rs) for unsupported mutable/aliased shapes.
     - Run differential parity against Rattle's interpreter, AddressSanitizer, 32-bit targets (`wasm32`, `armv7`), and **Miri** (including 4-byte-aligned `i686` and big-endian `s390x` checks) via `just ci` and `just miri`.
     - Update [`docs/mir2rs.md`](/docs/mir2rs.md) documenting `exact` enums/`Option` and `TRef<'a>` borrowed views.

## Closes

- [mir2rs: allow returning borrowed references (&T) to Value structs with Vec/Option/enum fields](https://github.com/kixel-ai/snek/issues/629) - enables zero-copy borrowed lookups and `&self` methods on `Value` structs

## Related

- [Unify safe boundary type classification in rattle-lower across mir2rs, snek-ffi, and web](/quest/m9/unify-rattle-lower-boundary-schema.md) - consolidates shared boundary classification in `rattle-lower`
- [Inline SIMD wrappers and lower scalar splat shifts directly in mir2rs](/quest/m9/mir2rs-simd-inline-and-scalar-shifts.md) - sibling `mir2rs` downstream ergonomics quest
