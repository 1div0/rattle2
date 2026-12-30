# [M] Export fixed-array refs, Option refs, borrowed Value-with-Vec inputs, Copy-struct slices, and disjoint mut-Vec borrows in mir2rs

## Goal

Close the three downstream `mir2rs` safe-export ergonomics and zero-copy gaps filed by `moq-dev/kodecs` (`kodecs-rtmp`, `kodecs-srt`, `kodecs-h265`) so Rust shells stop cloning parsed headers or weakening fixed-length/sans-IO signatures:

1. **Fixed-size array references (`#731`):** accept `&[T; N]` parameters directly where `T` is `exact` (preserving the compile-time length `N` in the generated Rust signature instead of forcing a slice or by-value copy).
2. **Disjoint `&mut Vec<T>` alongside borrowed results (`#731`):** use declared lifetime parameters in [`mir2rs/src/boundary.rs:168-199`](/mir2rs/src/boundary.rs#L168-L199) so signatures like `receive<'a>(&mut self, data: &'a [u8], out: &mut Vec<u8>) -> Result<Event<'a>, Fault>` are accepted when the return lifetime provably cannot borrow from the transient `&mut Vec<T>` bridge, while still refusing any result whose lifetime could alias a temporary MIR bridge.
3. **`&Option<T>` parameters where `T` is a transparent/value struct (`#732`):** accept `&Option<T>` by reference without forcing callers to clone or pass by value.
4. **Borrowed `&T` inputs for `Value` structs with `Vec` fields and `&[T]` outputs for `exact` `Copy` structs (`#733`):** allow exported functions to take `&T` (converting/borrowing without forcing caller-side clones of `Sps`/`Pps`/`SliceHeader`, or accepting `&T` / `TRef<'_>` cleanly alongside [`mir2rs-borrowed-value-views.md`](/quest/m9/mir2rs-borrowed-value-views.md)) and return `&[T]` where `T` is an `exact` `Copy` struct (e.g. `&[CodingUnit]`, `&[Coefficient]`).

Non-goals: introducing hidden deep clones on `&T` returns, accepting unsound lifetime aliasing across temporary MIR `Vec` conversions, or relying on unspecified Rust `Option<T>` layouts via pointer casts.

## Plan

Decided 2026-12-30 (maintainer, `/quest-plan` 24h PR audit):
- ✅ Group the three tightly coupled `mir2rs` safe-surface export issues (`#731`, `#732`, `#733`) into one `[M]` quest over `mir2rs/src/{boundary,surface}.rs` and `rattle-lower/src/safe.rs` so `kodecs-rtmp`, `kodecs-srt`, and `kodecs-h265` get clean zero-copy Rust exports without overlapping edits across three PRs (rejected: leaving these ergonomics gaps untriaged).

Implementation steps:

1. **`&[T; N]` parameters and `&[T]` returns of `exact` `Copy` structs (`#731`, `#733`):**
   - Lift the `&[T; N]` refusal in `rattle-lower/src/safe.rs` / `mir2rs/src/surface.rs` when `T` is `exact` (forwarding the pointer directly into MIR with compile-time layout assertions matching `[T; N]` across all three target layouts: 64-bit, 32-bit 4-byte-aligned `i686`, 32-bit 8-byte-aligned `wasm32`/`armv7`, and big-endian).
   - Lift `&[T]` return restrictions for `exact` `Copy` structs (`#[repr(C)]` structs with verified size/align/field-offset assertions matching MIR on all three layouts), returning `&'a [T]` directly with zero copy.
2. **Lifetime-aware temporary-bridge check for `&mut Vec<T>` + borrowed return (`#731`):**
   - Refine [`mir2rs/src/boundary.rs:168-199`](/mir2rs/src/boundary.rs#L168-L199) so a temporary MIR bridge (such as `&mut Vec<T>`) only triggers `"its result could keep a value that MIR only has for the call"` when the result type actually mentions the temporary argument's lifetime (or has an elided/unconstrained lifetime that could unify with it).
   - Keep fail-closed refusal whenever the result could borrow from the `&mut` argument (adding explicit negative refusal tests in [`mir2rs/tests/refuse.rs`](/mir2rs/tests/refuse.rs)).
3. **`&Option<T>` parameters (`#732`) and `&T` parameters for `Value` structs with `Vec` fields (`#733`):**
   - Lower `&Option<T>` where `T` is an exported `Value` / transparent struct into a temporary MIR `Option<mir::T>` on the stack for the call (borrowing `T` by reference if `exact`, or marshaling fields without cloning `Vec` buffers when `Vec` fields are only read via MIR slice/borrowed representation; never mutating caller-owned Rust `Vec` headers).
   - For `&T` where `T` is a `Value` struct containing `Vec` fields (`#733`), either accept `TRef<'_>` (when [`mir2rs-borrowed-value-views.md`](/quest/m9/mir2rs-borrowed-value-views.md) has landed) AND/OR construct a read-only stack `mir::T` borrowing the Rust `Vec`'s `(ptr, len, cap)` for the duration of the call (refusing `&mut T` and refusing any return lifetime borrowing from that stack temporary unless proven safe), verifying under Miri that no provenance/aliasing rules are violated.
   - Update `snek-semver` if any new exported signature shape needs tracking, and document supported parameter/return shapes in [`docs/mir2rs.md`](/docs/mir2rs.md).
4. **Verification (proven vs tested):**
   - **Proven:** unchanged 64-bit Rattle MIR proofs.
   - **Tested only:** add boundary round-trip and negative refusal tests in `mir2rs/tests/` (covering `&[u8; 32]`, `receive<'a>(&mut self, &'a [u8], &mut Vec<u8>) -> Result<Event<'a>, Fault>`, `&Option<TransparentStruct>`, `&StructWithVec`, `&[CopyStruct]`, and lifetime-aliasing refusals), verify differential agreement against Rattle's interpreter, and run ASan, 32-bit targets (`wasm32`, `armv7`), **Miri** (`i686` + `s390x`), and `just ci`.

## Closes

- [mir2rs: export &[T; N] parameters, and &mut Vec next to a result that borrows another argument](https://github.com/kixel-ai/snek/issues/731)
- [mir2rs: accept `&Option<T>` parameters where T is a transparent struct](https://github.com/kixel-ai/snek/issues/732)
- [mir2rs: export functions that borrow structs with a Vec, and slices of structs](https://github.com/kixel-ai/snek/issues/733)

## Related

- [Layout-match mir2rs enums and emit TRef<'a> views for Value structs](/quest/m9/mir2rs-borrowed-value-views.md) - complementary borrowed-return views for `Value` structs
