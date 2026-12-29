# [S] Emit sound covariant and contravariant PhantomData lifetimes on mir2rs opaque handles

## Goal

Consume Rattle's soundness-checked `Shape.variances` from `rpkg` v2 (provided by [`/quest/m12/rpkg-v2-interface-and-mir2rs-soundness.md`](/quest/m12/rpkg-v2-interface-and-mir2rs-soundness.md)) so [`mir2rs`](/mir2rs) emits covariant (`&'a ()`), contravariant (`fn(&'a ())`), or invariant (`fn(&'a ()) -> &'a ()`) `PhantomData` markers on opaque handles—unblocking lifetime-shortening opaque cursors such as [`moq-dev/kodecs#824`](https://github.com/moq-dev/kodecs/pull/824)'s AMF0 `Values<'a>` / `Properties<'a>` and [`rattle/boundary`](/rattle/boundary)'s `Reader<'a>`—while preserving invariance for `Head::Function` parameters on non-`Custom` types, unused lifetimes, interior-mutable slots, and conservatively unverified private bare pointers (until [`kixel-ai/rattle#149`](https://github.com/kixel-ai/rattle/issues/149)), and teaching [`snek-semver`](/snek-semver) to flag variance tightening or polarity flips as breaking while treating loosening as additive.

Non-goals: adding manual per-type variance annotations in `snek.toml`, adding `#[may_dangle]` to generated `Drop` impls, waiting on unrelated [`kixel-ai/rattle#100`](https://github.com/kixel-ai/rattle/issues/100), or introducing a separate `SCHEMA_VERSION = 3` bump.

## Plan

Decided 2026-12-29 (maintainer, `/quest-import` for [`#682`](https://github.com/kixel-ai/snek/issues/682)):
- ✅ Plan this `[S]` covariance/contravariance quest and fold `Shape.variances` into unclaimed [`/quest/m12/rpkg-v2-interface-and-mir2rs-soundness.md`](/quest/m12/rpkg-v2-interface-and-mir2rs-soundness.md) to keep one coordinated `SCHEMA_VERSION = 1 -> 2` bump (rejected: covariance-only; separate future `SCHEMA_VERSION = 3` bump; `WontFix`; manual per-type annotation; waiting on unrelated `kixel-ai/rattle#100`).

Verified baseline and soundness contract:
- [`mir2rs/src/boundary.rs:321-334`](/mir2rs/src/boundary.rs#L321-L334) currently emits `fn(&{it} ()) -> &{it} ()` unconditionally for every lifetime in `shape.lifetimes`.
- In pinned Rattle (`02de178b`), `compiler/resolve/src/inferred/variance.rt:22-272` computes each type's `Definition::variances()` (encoded in `.rti` at `compiler/types/src/definition.rt:149,611`) over **all** public and private fields, setting unused parameters to `Variance::Invariant` (`settled()` at `variance.rt:53`), `UnsafeCell` to `Invariant` (`variance.rt:32`), and `&'a mut T` to `[Covariant, Invariant]` (`variance.rt:183`). Private fields alone do **not** force `Invariant` (`Reader<'a> { rest: &'a [u8] }`, `Values<'a>`, and `Properties<'a>` all get `Covariant` from `.rti`).
- **Why no `has_owns` override is needed:** In pinned Rattle (`02de178b`), `logic/ownership/src/Stored/Meaning.antt:81-87,150-157` defines both `holds` (`to_depth`) and `shared_as` as existentially closed downward under `Subtype U T` uniformly for `Meaning::Fields` and `Meaning::Owns` (`impl Owns`) types, using `head.variances` (`ownership.rt:199-236`, which takes `Definition::variances()` directly for `ProofView::Custom` / `impl Owns` types since `unvarying.rt:17` skips `!is_its_fields` per `markers.rt:72-73`). Thus Rattle's own proofs already cover variance soundness for `impl Owns` types and structs wrapping them (including contravariant `impl Owns` types using `PhantomData<fn(&'a ())>`), while unused lifetimes on `impl Owns` types already stay `Invariant` via `variance.rt:53`.
- **How `unvarying.rt`'s `Head::Function` override is enforced for private fields:** In `compiler/proving/statements/src/data/unvarying.rt:1-74`, parameters placed under `Head::Function` (`fn(...)`) in non-`Custom` (`is_its_fields`) types are forced `Invariant` in the logic even when `Definition::variances()` allows them to vary (`ownership.rt:212`). Because `.rti` strips private fields ([`rattle/mirtext/src/private.rt:1-3`](/rattle/mirtext/src/private.rt#L1-L3), [`checked.rt:53-55`](/rattle/mirtext/src/checked.rt#L53-L55)), `.rti` does not yet serialize `unvarying` (tracked in [`kixel-ai/rattle#149`](https://github.com/kixel-ai/rattle/issues/149)), and MIR lowers both `Head::Reference` and `Head::Function` to `mir::Ty::NonNull` (`compiler/lower/order/src/simple.rt:300`), `rattle/mirtext` in `rpkg` v2 computes `Shape.variances` by intersecting `.rti` `Definition::variances()` with a fail-closed `may_reach_fn_pointer` walk over `.rti` public fields and `.mir` private fields (`units: &[Unit]`, recursing through verified `fn`-free stdlib containers and `PhantomData` args, stopping at `ProofView::Custom` private fields while checking their args, and failing closed to `Invariant` on any unallowlisted `Ty::NonNull`/`Ty::RawPointer` or non-allowlisted struct like `BuildHasherDefault`). Once `kixel-ai/rattle#149` lands, `mirtext` can replace the MIR walk with exact `.rti` `unvarying` bits without another `rpkg` schema bump (an additive relaxation for private bare `&'a T` fields).
- **Dropck safety:** `mir2rs` emits plain `impl<'a> Drop for Handle<'a>` with no `#[may_dangle]`, so Rust's drop checker still enforces strict dropck (requiring `'a` to outlive the drop point) on covariant `PhantomData<&'a ()>`.
- **`Send`/`Sync` safety:** [`rattle/mirtext/src/checked.rt:175-186,217-237`](/rattle/mirtext/src/checked.rt#L175-L186) requires `is_for_all` (unbounded lifetimes) for `is_send`, `is_sync`, and `drop_of`, so lifetime variance cannot violate `Send`/`Sync` impls; `*mut ()` remains in `PhantomData` to suppress auto-`Send`/`Sync` when not proved.

Implementation steps:

1. **Emit per-lifetime variance markers in [`mir2rs/src/boundary.rs:321-334`](/mir2rs/src/boundary.rs#L321-L334):**
   - Fail closed if `shape.variances.len() != shape.lifetimes.len()`.
   - Keep `*mut ()` first in `PhantomData<(...)>` and emit each lifetime slot from `shape.lifetimes.iter().zip(&shape.variances)`:
     - `Variance::Covariant` -> `&{it} ()`
     - `Variance::Contravariant` -> `fn(&{it} ())`
     - `Variance::Invariant` (including interior mutability, `&'a mut &'b T` in `'b`, `Head::Function` on non-`Custom` types, conservatively unverified private bare pointers until `kixel-ai/rattle#149`, and unused lifetimes) -> `fn(&{it} ()) -> &{it} ()`
   - Keep plain `impl{generics} Drop` (no `#[may_dangle]`) and existing `is_send`/`is_sync` guards unchanged.

2. **Track lifetime variance changes in [`snek-semver/src/lib.rs:340-435`](/snek-semver/src/lib.rs#L340-L435):**
   - In `Comparator::shape()`, compare `old.variances` vs `new.variances` per lifetime parameter (when `old.lifetimes == new.lifetimes`):
     - Loosening (`Invariant -> Covariant` or `Invariant -> Contravariant`) is **additive**.
     - Tightening (`Covariant -> Invariant` or `Contravariant -> Invariant`) or polarity flip (`Covariant <-> Contravariant`) is **breaking**.
   - Ensure the read-only v1 baseline adapter in `snek-semver` / [`snek-release/src/rattle.rs`](/snek-release/src/rattle.rs) represents absent v1 `variances` as all-`Invariant` (matching what v1 `mir2rs` actually emitted), so upgrading from v1 to v2 with newly covariant handles is reported as additive rather than a false breaking change.

3. **Verification (proven vs tested):**
   - **Proven:** Rattle's 64-bit MIR variance and subtyping proofs (`logic/statements/src/Proofs/Variance.antt`) cover only the 64-bit MIR.
   - **Tested only:**
     - Compile-pass tests (extending [`rattle/boundary`](/rattle/boundary) / `mir2rs/tests/`): covariant lifetime shortening (`Reader<'static>` / `Values<'static>` -> `'a`), covariant handle with `Drop` verifying dropck still rejects dangling borrows, covariant `impl Owns` and an outer struct wrapping it, and contravariant lengthening (e.g., an `impl Owns` handle with `PhantomData<fn(&'a ())>`).
     - Compile-fail negative fixtures confirming `Cell<&'a u8>`, `&'a mut &'b u8` (in `'b`), unused `'a` (both plain and `impl Owns` with no `'a` in fields), public or private `fn(&'a u8)` / `fn() -> &'a u8` (`Head::Function`), `BuildHasherDefault<&'a u8>`, and private bare `&'a u8` (conservative fail-closed until `kixel-ai/rattle#149`) remain invariant and fail to coerce.
     - Miri runs over covariant handles with `Drop` and shared borrows.
     - `snek-semver` unit tests covering loosening (additive), tightening (breaking), polarity flips (breaking), and v1-baseline -> v2-covariant (additive).
     - Update [`docs/mir2rs.md`](/docs/mir2rs.md) and run `just ci` and `just miri`.

## Closes

- [mir2rs: preserve covariance for opaque cursors with provably shared borrows](https://github.com/kixel-ai/snek/issues/682)

## Required

- [Bump rpkg schema v2 to fix From/TryFrom UB, callback silent aborts, and interface blind spots](/quest/m12/rpkg-v2-interface-and-mir2rs-soundness.md) - supplies soundness-checked `Shape.variances` in `rpkg` v2

## Related

- [Emit RefUnwindSafe on opaque handles without transitive interior mutability](/quest/m9/mir2rs-opaque-ref-unwind-safe.md) - independent opaque-handle ergonomics quest (does not depend on `rpkg` v2)
- [`kixel-ai/rattle#149`](https://github.com/kixel-ai/rattle/issues/149) - upstream fork follow-up to serialize per-parameter `unvarying` flags on `Definition` in `.rti` (allowing private bare `&'a T` fields to relax from conservative `Invariant` to `Covariant` additively)
- [`moq-dev/kodecs#824`](https://github.com/moq-dev/kodecs/pull/824) - downstream AMF0 `Values<'a>` / `Properties<'a>` consumer

## Hosts

- linux - runs `mir2rs` compile-pass/compile-fail tests, Miri, `snek-semver`, and `just ci`
