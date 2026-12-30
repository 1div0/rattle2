# [S] Guard 32-bit mir2rs repr.valid and NonZero construction in place

## Goal

Prevent 32-bit [`mir2rs`](/mir2rs) code from constructing or exposing invalid zero or out-of-range `repr.valid` values (including `NonZero<T>` written in place through `&mut [NonZero<T>; N]`, `&mut [NonZero<T>]`, `&mut NonZero<T>`, returned slices, `Vec<NonZero<T>>`, exact `#[repr(C)]` structs, and internal niche-packed `Option<NonZero<T>>`) by emitting 32-bit-only `rt::must` validity checks at MIR construction, transmute, and store sites while keeping 64-bit codegen unchecked and never rejecting valid 64-bit crates at translate time.

Non-goals: scanning containers post-call at the crate boundary (`O(N)` and misses internal `Option<NonZero<T>>` niche corruption), refusing `NonZero<T>` containers on 32-bit targets, fixing the sibling `mir2llvm` `wasm32` 32-bit `repr.valid` gap (tracked in [`#760`](https://github.com/kixel-ai/snek/issues/760)), or proving 32-bit `core`/`alloc`/`std` in Rattle (tracked in [`kixel-ai/rattle#11`](https://github.com/kixel-ai/rattle/issues/11)).

## Plan

Decided 2026-12-29 (`/quest-import` triage for [`#719`](https://github.com/kixel-ai/snek/issues/719)):
- ✅ Guard `repr.valid` intervals on 32-bit targets at MIR `Rvalue::Construct`, `Intrinsic::Transmute`, and `Statement::Store` sites (plus 32-bit-safe validation of `Constant::Aggregate`), keeping 64-bit unchecked where Rattle's 64-bit proof applies (rejected: post-call boundary scans, which are `O(N)` and miss internal `Option<NonZero<T>>` niche corruption; refusing `NonZero` containers on 32-bit, which breaks portability; waiting on `kixel-ai/rattle#11`, which leaves live 32-bit UB open).

Verified baseline on `main`:
- PR `#714` (`96cfa8545`) only guarded by-value `Surface::NonZero(_)` returns in [`mir2rs/src/surface.rs:378-384`](/mir2rs/src/surface.rs#L378-L384).
- Because `exact()` in [`rattle-lower/src/safe.rs:106-114`](/rattle-lower/src/safe.rs#L106-L114) marks `Surface::NonZero(name)` (`!name.ends_with("128")`) as layout-exact, `mir2rs` passes raw storage directly without calling `outgoing` on `&mut [NonZero<T>; N]`, `&mut [NonZero<T>]`, `&mut NonZero<T>`, returned slices, `Vec<NonZero<T>>`, and exact `#[repr(C)]` structs containing `NonZero<T>` ([`mir2rs/src/surface.rs:114-128`](/mir2rs/src/surface.rs#L114-L128), [`167-181`](/mir2rs/src/surface.rs#L167-L181), [`248-267`](/mir2rs/src/surface.rs#L248-L267), [`388-396`](/mir2rs/src/surface.rs#L388-L396), [`457-468`](/mir2rs/src/surface.rs#L457-L468); [`mir2rs/src/boundary.rs:516-540`](/mir2rs/src/boundary.rs#L516-L540)).
- MIR also uses `repr.valid` ([`rattle-ir/src/syntax.rs:113-114`](/rattle-ir/src/syntax.rs#L113-L114), [`rattle-ir/src/layout.rs:534-546`](/rattle-ir/src/layout.rs#L534-L546)) for niche packing (e.g., `0` as `None` in `Option<NonZero<T>>`), so 32-bit wrapping `usize` arithmetic can silently corrupt internal niche tags before any boundary crossing — and covers PR `#639`'s exact `Option<NonZero<T>>` and `TRef<'a>` views once landed.

Implementation steps:

1. **Add a 32-bit-only `repr.valid` check helper in [`mir2rs-rt/src/rt.rs`](/mir2rs-rt/src/rt.rs):**
   - Alongside `rt::must` / `rt::overflow` ([`mir2rs-rt/src/rt.rs:15-56`](/mir2rs-rt/src/rt.rs#L15-L56)) and `rt::non_null_field` ([`mir2rs-rt/src/rt.rs:617-630`](/mir2rs-rt/src/rt.rs#L617-L630)), provide a `#[inline(always)]` helper (or emit `#[cfg(not(target_pointer_width = "64"))]`) that checks `first <= bits && bits <= last` and aborts cleanly via `rt::must` / `rt::overflow` (never unwinding into translated code), compiling to a no-op on `#[cfg(target_pointer_width = "64")]`.
   - **Signed-width trap:** `repr.valid` stores unsigned bit intervals `(u64, u64)` (e.g., `(1, u64::MAX)` for `NonZero<isize>` / `NonZero<i*>`). Always cast signed integer fields to the **unsigned integer of the exact same width** first (e.g., `val as usize as u64`, `val as u32 as u64`, `val as u8 as u64` — **never** sign-extending `val as i64 as u64`), so `-1isize` maps to `0xffff_ffff` on 32-bit (valid), `-1i8` maps to `0xff` (valid), and `0` aborts.
   - **Multi-field `repr.valid` & native byte order:** MIR fixtures allow multi-field structs with `repr.valid` (e.g., [`mir2rs/tests/runs.rs:371`](/mir2rs/tests/runs.rs#L371), `type A::Pair { variant(u32, u32) valid 0 1000 }`). Handle single scalar integer fields directly with the zero-extended width cast; for multi-field `repr.valid` structs (`size <= 8`), read the `size`-byte value in **native byte order** just as `rt::tag` does ([`mir2rs-rt/src/rt.rs:785-799`](/mir2rs-rt/src/rt.rs#L785-L799), matching [`docs/mir2rs.md`](/docs/mir2rs.md#target-layouts)), or if a shape cannot be checked, emit a **32-bit-only** `#[cfg(not(target_pointer_width = "64"))]` `compile_error!` or runtime abort — never a translate-time error that blocks 64-bit targets.

2. **Emit 32-bit `repr.valid` guards at MIR construction, transmute, store, and constant sites ([`mir2rs/src/body.rs`](/mir2rs/src/body.rs), [`mir2rs/src/emit.rs`](/mir2rs/src/emit.rs)):**
   - **`Rvalue::Construct` ([`mir2rs/src/body.rs:1244-1261`](/mir2rs/src/body.rs#L1244-L1261)):** when the constructed named type has `repr.valid = Some((first, last))`, emit the 32-bit-only validity check before constructing the value.
   - **`Intrinsic::Transmute` ([`mir2rs/src/body.rs:1609-1619`](/mir2rs/src/body.rs#L1609-L1619)):** inspect the destination type recursively (including single-variant newtype wrappers such as `NonZero<T>` wrapping `InnerUsize`, structs, tuples, and arrays) and emit 32-bit-only `repr.valid` checks on the transmuted value's constrained fields. Because `mir2rs` emits one Rust source for both 32-bit and 64-bit targets, if a composite transmute target containing `repr.valid` (such as an enum) cannot be checked field-by-field, emit a **32-bit-only** `#[cfg(not(target_pointer_width = "64"))]` `compile_error!` or runtime abort rather than failing translation on 64-bit.
   - **`Statement::Store` ([`mir2rs/src/body.rs:473-485`](/mir2rs/src/body.rs#L473-L485)):** when `place.ty` has `repr.valid` or `place.projections` writes directly into a field of a `repr.valid` struct, emit the 32-bit-only validity check before writing.
   - **`Constant::Aggregate` ([`mir2rs/src/emit.rs:713-720`](/mir2rs/src/emit.rs#L713-L720)):** validate scalar constant fields of `repr.valid` aggregates — failing closed at translate time if invalid on all targets, or emitting a 32-bit-only `const` assertion / `compile_error!` if validity depends on 32-bit pointer width.
   - Keep the existing by-value `Surface::NonZero(_)` guard at [`mir2rs/src/surface.rs:378-384`](/mir2rs/src/surface.rs#L378-L384) as a cheap defensive boundary backstop (in case raw-pointer aliasing writes through `*mut usize`).

3. **Verification and docs (proven vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged (32-bit `core`/`alloc`/`std` proofs remain tracked in `kixel-ai/rattle#11`).
   - **Tested only:**
     - Add Miri (`x86_64`, `i686`, and big-endian `s390x`) plus `wasm32`/`armv7` build/run regression tests in `mir2rs/tests/` covering: `&mut [NonZero<usize>; 1]`, `&mut [NonZero<usize>]`, returned `&[NonZero<usize>]`, `Vec<NonZero<usize>>`, exact `#[repr(C)]` struct containing `NonZero<usize>`, internal `Option<NonZero<usize>>` niche preservation, `NonZero<isize>` (`-1` valid, `0` aborts cleanly), `NonZero<u32>` derived from wrapped 32-bit `usize`, `Intrinsic::Transmute` into `NonZero<usize>`/`InnerUsize` (plus an uncheckable composite transmute confirming 64-bit still builds while 32-bit fails closed), multi-field `repr.valid` (`A::Pair`) in native byte order, and invalid `Constant::Aggregate` refusal.
     - Add a codegen test asserting the 64-bit generated path remains unchecked (only `#[cfg(not(target_pointer_width = "64"))]` carries the check, matching `rt::must`).
     - Rewrite the 32-bit fallback paragraph in [`docs/mir2rs.md`](/docs/mir2rs.md#target-layouts) (line 223, which currently states *"Nothing checks one that MIR writes in place, as through a `&mut [NonZero<usize>; 2]` or in a `Vec` of them."*) to document the 32-bit `repr.valid` guards accurately, and run `just miri` and `just ci`.

## Closes

- [mir2rs: a NonZero that MIR writes in place can be zero on 32-bit targets](https://github.com/kixel-ai/snek/issues/719)

## Related

- [Layout-match mir2rs enums and emit TRef<'a> views for Value structs](/quest/m9/mir2rs-borrowed-value-views.md) - introduces exact `Option<NonZero<T>>` and `TRef<'a>` views whose 32-bit niche soundness this secures
- [mir2llvm: wasm32 constructs repr.valid / NonZero values without 32-bit validity traps](https://github.com/kixel-ai/snek/issues/760) - sibling 32-bit `repr.valid` niche gap in the `wasm32` backend
- [`kixel-ai/rattle#11`](https://github.com/kixel-ai/rattle/issues/11) - upstream fork work to prove 32-bit `core`/`alloc`/`std`, after which 32-bit overflow/validity guards can be reconsidered

## Hosts

- linux - runs `mir2rs` tests, `x86_64`/`i686`/`s390x` Miri, `wasm32`/`armv7` builds, and `just ci`
