# [S] Emit sound covariant and contravariant PhantomData lifetimes on mir2rs opaque handles

## Goal

Consume Rattle's soundness-checked `Shape.variances` from `rpkg` v2 (provided by [`/quest/m12/rpkg-v2-interface-and-mir2rs-soundness.md`](/quest/m12/rpkg-v2-interface-and-mir2rs-soundness.md)) so [`mir2rs`](/mir2rs) emits covariant (`&'a ()`), contravariant (`fn(&'a ())`), or invariant (`fn(&'a ()) -> &'a ()`) `PhantomData` markers on opaque handles—unblocking lifetime-shortening opaque cursors such as [`moq-dev/kodecs#824`](https://github.com/moq-dev/kodecs/pull/824)'s AMF0 `Values<'a>` / `Properties<'a>`—while keeping invariance for `Head::Function` parameters, custom `Owns` (`shape.has_owns`), unused lifetimes, and interior-mutable slots, and teaching [`snek-semver`](/snek-semver) to flag variance tightening or polarity flips as breaking while treating loosening as additive.

Non-goals: adding manual per-type variance annotations in `snek.toml`, adding `#[may_dangle]` to generated `Drop` impls, waiting on unrelated [`kixel-ai/rattle#100`](https://github.com/kixel-ai/rattle/issues/100), or introducing a separate `SCHEMA_VERSION = 3` bump.

## Plan

Decided 2026-12-29 (maintainer, `/quest-import` for [`#682`](https://github.com/kixel-ai/snek/issues/682)):
- ✅ Plan this `[S]` covariance/contravariance quest and fold `Shape.variances` into unclaimed [`/quest/m12/rpkg-v2-interface-and-mir2rs-soundness.md`](/quest/m12/rpkg-v2-interface-and-mir2rs-soundness.md) to keep one coordinated `SCHEMA_VERSION = 1 -> 2` bump (rejected: covariance-only; separate future `SCHEMA_VERSION = 3` bump; `WontFix`; manual per-type annotation; waiting on unrelated `kixel-ai/rattle#100`).

Verified baseline and soundness contract:
- [`mir2rs/src/boundary.rs:321-334`](/mir2rs/src/boundary.rs#L321-L334) currently emits `fn(&{it} ()) -> &{it} ()` unconditionally for every lifetime in `shape.lifetimes`.
- In pinned Rattle (`02de178b`), `compiler/resolve/src/inferred/variance.rt:22-272` computes each type's variances (`Definition::variances()` in `compiler/types/src/definition.rt:149,608,702-727`), proved sound in `logic/statements/src/Proofs/Variance.antt` and `compiler/proving/statements/src/data/ownership.rt:199-236`, while `compiler/proving/statements/src/data/unvarying.rt:1-74` conservatively forces parameters under `Head::Function` to `Invariant`.
- Because [`rattle/mirtext/src/private.rt:1-3,71`](/rattle/mirtext/src/private.rt#L1-L3) strips lifetimes from private MIR fields, `Shape.variances` is emitted by `rattle/mirtext` directly from the compiler's `.interface` (in `rpkg` v2), intersected with `unvarying.rt`'s `Head::Function` override and forced to `Invariant` whenever `shape.has_owns` is true, a parameter is unused/bivariant, or a field transitively reaches hidden/function-pointer positions.
- **Dropck safety:** `mir2rs` emits plain `impl<'a> Drop for Handle<'a>` with no `#[may_dangle]`, so Rust's drop checker still enforces strict dropck (requiring `'a` to outlive the drop point) on covariant `PhantomData<&'a ()>`.
- **`Send`/`Sync` safety:** [`rattle/mirtext/src/checked.rt:175-186,217-237`](/rattle/mirtext/src/checked.rt#L175-L186) requires `is_for_all` (unbounded lifetimes) for `is_send`, `is_sync`, and `drop_of`, so lifetime variance cannot violate `Send`/`Sync` impls; `*mut ()` remains in `PhantomData` to suppress auto-`Send`/`Sync` when not proved.

Implementation steps:

1. **Emit per-lifetime variance markers in [`mir2rs/src/boundary.rs:321-334`](/mir2rs/src/boundary.rs#L321-L334):**
   - Fail closed if `shape.variances.len() != shape.lifetimes.len()`.
   - Keep `*mut ()` first in `PhantomData<(...)>` and emit each lifetime slot from `shape.lifetimes.iter().zip(&shape.variances)`:
     - `Variance::Covariant` -> `&{it} ()`
     - `Variance::Contravariant` -> `fn(&{it} ())`
     - `Variance::Invariant` (including interior mutability, `&'a mut &'b T` in `'b`, `Head::Function`, `shape.has_owns`, and unused/bivariant lifetimes) -> `fn(&{it} ()) -> &{it} ()`
   - Keep plain `impl{generics} Drop` (no `#[may_dangle]`) and existing `is_send`/`is_sync` guards unchanged.

2. **Track lifetime variance changes in [`snek-semver/src/lib.rs:340-435`](/snek-semver/src/lib.rs#L340-L435):**
   - In `Comparator::shape()`, compare `old.variances` vs `new.variances` per lifetime parameter (when `old.lifetimes == new.lifetimes`):
     - Loosening (`Invariant -> Covariant` or `Invariant -> Contravariant`) is **additive**.
     - Tightening (`Covariant -> Invariant` or `Contravariant -> Invariant`) or polarity flip (`Covariant <-> Contravariant`) is **breaking**.
   - Ensure the read-only v1 baseline adapter in `snek-semver` / [`snek-release/src/rattle.rs`](/snek-release/src/rattle.rs) represents absent v1 `variances` as all-`Invariant` (matching what v1 `mir2rs` actually emitted), so upgrading from v1 to v2 with newly covariant handles is reported as additive rather than a false breaking change.

3. **Verification (proven vs tested):**
   - **Proven:** Rattle's 64-bit MIR variance and subtyping proofs (`logic/statements/src/Proofs/Variance.antt`) cover only the 64-bit MIR.
   - **Tested only:**
     - Compile-pass tests (extending [`rattle/boundary`](/rattle/boundary) / `mir2rs/tests/`): covariant lifetime shortening (`Reader<'static>` / `Values<'static>` -> `'a`), covariant handle with `Drop` verifying dropck still rejects dangling borrows, and contravariant lengthening.
     - Compile-fail negative fixtures confirming `Cell<&'a u8>`, `&'a mut &'b u8` (in `'b`), unused `'a`, `fn(&'a u8)` (`Head::Function`), and custom `Owns` (`has_owns == true`) remain invariant and fail to coerce.
     - Miri runs over covariant handles with `Drop` and shared borrows.
     - `snek-semver` unit tests covering loosening (additive), tightening (breaking), polarity flips (breaking), and v1-baseline -> v2-covariant (additive).
     - Update [`docs/mir2rs.md`](/docs/mir2rs.md) and run `just ci` and `just miri`.

## Closes

- [mir2rs: preserve covariance for opaque cursors with provably shared borrows](https://github.com/kixel-ai/snek/issues/682)

## Required

- [Bump rpkg schema v2 to fix From/TryFrom UB, callback silent aborts, and interface blind spots](/quest/m12/rpkg-v2-interface-and-mir2rs-soundness.md) - supplies soundness-checked `Shape.variances` in `rpkg` v2

## Related

- [Emit RefUnwindSafe on opaque handles without transitive interior mutability](/quest/m9/mir2rs-opaque-ref-unwind-safe.md) - independent opaque-handle ergonomics quest (does not depend on `rpkg` v2)
- [`moq-dev/kodecs#824`](https://github.com/moq-dev/kodecs/pull/824) - downstream AMF0 `Values<'a>` / `Properties<'a>` consumer

## Hosts

- linux - runs `mir2rs` compile-pass/compile-fail tests, Miri, `snek-semver`, and `just ci`
