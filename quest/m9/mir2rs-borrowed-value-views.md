# [M] Layout-match mir2rs enums and emit TRef<'a> views for Value structs

## Goal

Close [#629](https://github.com/kixel-ai/snek/issues/629) (blocking `moq-dev/kodecs#745` `kodecs-h265` from keeping `Parser`'s `Sps`/`Pps` storage in native Rattle) so [`mir2rs`](/mir2rs) supports zero-copy borrowed lookups and `&self` methods on exported `Kind::Value` structs containing `enum`, `Option`, or `Vec` fields without hidden deep clones:

1. **Layout-match `mir2rs`-emitted `enum`s and Rust-guaranteed `Option` niches** so `Value` structs composed strictly of scalars, arrays, `mir2rs`-emitted `#[repr(C, ...)]` enums, and Rust-guaranteed null-pointer-optimization `Option`s (`Option<NonZero*>`) become `exact` and return plain `&T` (and `Option<&T>`) directly.
2. **Emit zero-copy `#[repr(transparent)]` borrowed view types (`TRef<'a>`)** with field getters (returning scalars, `&[E]`/`&str`, nested `FieldRef<'a>`, `Option<...>` decoded from MIR tags, and explicit `.to_owned()`) for all other non-exact `Value` structs (including structs with `Vec`, `String`, or general `Option<T>` such as `Option<u32>` whose Rust `core::option::Option` layout is unspecified), allowing `&self` methods and borrowed returns (`Option<SpsRef<'_>>`) without full-struct copies.

Non-goals: relying on unspecified `core::option::Option<T>` layouts (e.g., `Option<u32>`) via pointer casts, adding hidden recursive `Vec` cloning on `&T` returns, supporting `&mut T` returns to non-exact `Value` structs, or extending Rattle's MIR proof beyond the MIR boundary.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Do both: layout-match enums that `mir2rs` emits with an explicit `#[repr(C, ...)]` plus Rust-guaranteed NPO `Option` cases so eligible `Value` structs return plain `&T` directly, AND emit zero-copy `#[repr(transparent)]` `TRef<'a>` borrowed views (with field getters + explicit `.to_owned()`) for non-exact `Value` structs (those with `Vec`, `String`, or general `Option<T>` whose Rust layout is unspecified) (rejected: always emitting `TRef<'a>` proxies for all non-exact `Value` structs; keeping structs containing `Vec` disallowed for borrowed returns).

Implementation steps:

1. **Sound `exact` eligibility for `mir2rs`-emitted enums and Rust-guaranteed `Option` niches (`rattle-lower` + `mir2rs`):**
   - Extend `exact()` in [`rattle-lower/src/safe.rs:110-127`](/rattle-lower/src/safe.rs#L110-L127) and layout emission in [`mir2rs/src/boundary.rs`](/mir2rs/src/boundary.rs) ONLY for types whose Rust memory layout and tag encoding are guaranteed by the Rust language specification to match MIR on all three target layouts (64-bit, 32-bit 4-byte-aligned i686, 32-bit 8-byte-aligned wasm32/armv7, and big-endian):
     - Exported data-carrying enums (those whose variants are only names already are `Exact::Tag`) that `mir2rs` itself emits with an explicit `#[repr(C, u8)]` / `#[repr(C, i32)]` (matching MIR's tag type, explicit discriminant values, and exact field order/offsets, with compile-time `const` size/align/offset assertions).
     - `Option<T>` strictly where Rust guarantees null-pointer-style niche representation matching MIR's zero-niche layout (such as `Option<NonZero*>`). Keep general `Option<u32>` / `Option<Struct>` **non-exact** so `mir2rs` never casts a MIR pointer to a `core::option::Option` whose discriminant value/placement `rustc` does not guarantee.
   - Enable returning plain `&T` / `Option<&T>` and `&self` methods directly for `Value` structs whose fields are recursively `exact`.

2. **Zero-copy `TRef<'a>` borrowed view types for non-exact `Value` structs (`Vec`, `String`, general `Option<T>`):**
   - When an exported function returns `&T` / `Option<&T>` (or takes `&self` on a non-exact `Value` struct, currently rejected in [`mir2rs/src/surface.rs:409-421`](/mir2rs/src/surface.rs#L409-L421) and [`mir2rs/src/boundary.rs:271-278`](/mir2rs/src/boundary.rs#L271-L278)), emit a `#[repr(transparent)]` `Copy` view wrapper `TRef<'a>(&'a mir::T)` (preserving borrow lifetime `'a` against the lender):
     - Expose field getter methods that read directly from MIR's layout: plain values by copy, `exact` fields by `&'a F`, `Vec<E>` of exact `E` as `&'a [E]`, `String` as `&'a str`, general `Option<F>` decoded via MIR's tag (`rt::Enum::variant_of`) into Rust `Option<...>` without cloning the parent struct, and nested non-exact structs as `FRef<'a>`.
     - Expose explicit `.to_owned(&self) -> T` (using the existing `from_mir` converter) so costly deep conversions stay explicit per `AGENTS.md`.
     - Allow exported `&self` methods on `T` to be called on `TRef<'a>` directly with zero conversion (passing the underlying `*const mir::T` pointer straight into MIR).
     - Give each `&T` parameter that is refused because it would convert every element of a `Vec`, such as `&Sps` (`#733`), a `TRef<'_>` in Rust instead.
   - Refuse any mutable `&mut T` return or aliasing hazard by name, preserving `mir2rs`'s fail-loud rule.

3. **Verification (proven vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged.
   - **Tested only:**
     - Add boundary test cases (in [`rattle/boundary`](/rattle/boundary) or `mir2rs/tests/`) covering: (a) `Option<&S>` where `S` has a `mir2rs`-emitted `#[repr(C, ...)]` data enum and `Option<NonZeroU32>` (plain `&S` return), (b) `Option<VRef<'_>>` where `V` contains `Option<u32>` and `Vec<u8>` / `Vec<Nested>` + `&self` methods called on `VRef<'_>` without cloning, and (c) negative refusal tests in [`mir2rs/tests/refuse.rs`](/mir2rs/tests/refuse.rs) for unsupported mutable/aliased shapes.
     - Run differential parity against Rattle's interpreter, AddressSanitizer, 32-bit targets (`wasm32`, `armv7`), and **Miri** (including 4-byte-aligned `i686` and big-endian `s390x` checks) via `just ci` and `just miri`.
     - Update [`docs/mir2rs.md`](/docs/mir2rs.md) documenting `exact` enums, Rust-guaranteed `Option` niches, and `TRef<'a>` borrowed views.

## Closes

- [mir2rs: export functions that borrow structs with a Vec, and slices of structs](https://github.com/kixel-ai/snek/issues/733) - only `&Sps` is left: `Vui`'s `Hrd` has a `Vec<SubLayerHrd>`, whose elements have a `Vec` themselves, so an export has to take an `SpsRef<'_>`
- [mir2rs: allow returning borrowed references (&T) to Value structs with Vec/Option/enum fields](https://github.com/kixel-ai/snek/issues/629) - enables zero-copy borrowed lookups and `&self` methods on `Value` structs

## Related

- [Move mir2llvm::web onto ExportSchema and replace hardcoded JS crate renames](/quest/m9/web-on-rattle-lower-export-schema.md) - aligns `mir2llvm::web` with `rattle-lower`'s existing `ExportSchema`
