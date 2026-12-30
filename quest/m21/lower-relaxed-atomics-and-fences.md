# [S] Lower Order::Relaxed and ordered fences in mir2llvm, mir2rs, and mir2llvm-tv

## Goal

Add `Order::Relaxed` (LLVM `monotonic`, Rust `Ordering::Relaxed`, preserving valid `cmpxchg` failure ordering), ordered `Fence` (if `kixel-ai/rattle` adds an `Order` parameter to `Intrinsic::Fence`), and `AtomicBool::fetch_nand` in `mir2llvm` across [`rattle/mirtext`](/rattle/mirtext), [`rattle-ir`](/rattle-ir), [`rattle-lower`](/rattle-lower), [`mir2llvm`](/mir2llvm), [`mir2rs`](/mir2rs), and [`mir2llvm-tv`](/mir2llvm-tv); bump [`snek.toml`](/snek.toml) + per-arch `stdlib` bundles to the `kixel-ai/rattle#56` commit in the same PR (since in-tree crates such as [`rattle/boundary/src/numbers.rt`](/rattle/boundary/src/numbers.rt#L171) already use `Ordering::Relaxed` and would fail decoding before `Order::Relaxed` support lands); and verify end-to-end differential parity on `core`'s newly direct `fetch_{and,or,xor,nand,min,max}` calls (whose integer `Intrinsic::Fetch` lowering to LLVM `atomicrmw` and Rust `Atomic*::fetch_*` already exists).

Non-goals: re-implementing already-present integer direct atomic RMW lowering ([`rattle-ir/src/words.rs`](/rattle-ir/src/words.rs#L173), [`mir2llvm/src/intrinsic.rs`](/mir2llvm/src/intrinsic.rs#L514-L548), [`mir2rs/src/body.rs`](/mir2rs/src/body.rs#L1674-L1700), and [`mir2llvm-tv/src/lockstep.rs`](/mir2llvm-tv/src/lockstep.rs#L1728-L1748)), enabling `wasm32` `+atomics` threads (refused by [`mir2llvm/src/target.rs`](/mir2llvm/src/target.rs#L131-L134)), or weakening `AcquireRelease`/`SeqCst` semantics.

## Plan

Decided 2026-12-28 (maintainer, `/quest-import` for [`kixel-ai/rattle2#596`](https://github.com/kixel-ai/rattle2/issues/596)):
- ✅ Split `#596` into three independently gated `Waiting` quests in `quest/m21/`, matching `kixel-ai/rattle`'s companion `m1`/`m2` quests and distinct correctness/security bars (rejected: single combined `[XL]` quest; deferring quest creation until `kixel-ai/rattle` PRs land).
- ✅ Drop already-implemented direct atomic RMWs (`fetch_{and,or,xor,nand,min,max}` already exist across `rattle-ir`, `mir2llvm`, `mir2rs`, `mir2llvm-tv`) and upstream-dropped `abs_diff`; include missing `rattle/mirtext` + `rattle-ir` + `rattle-lower` plumbing and ordered `Fence` (if added by `kixel-ai/rattle`).

Exact MIR spelling for `relaxed` and whether `Intrinsic::Fence` carries an `Order` argument (versus lowering non-`SeqCst` fences to existing `fence seq_cst`) are provisional until `kixel-ai/rattle`'s `quest/m2/relaxed-atomics-and-direct-rmw.md` ([`kixel-ai/rattle#56`](https://github.com/kixel-ai/rattle/pull/56)) lands on `kixel-ai/rattle` `main`.

- **Compiler pin bump & bundle rebuild (bundled in this PR to avoid circular decoding failure):**
  - Existing in-tree crates (`rattle/boundary/src/numbers.rt:171`, `ffi_runtime`, `lock_free`, `native_relay`, `hosted/example`) already call `Ordering::Relaxed`, so `[rattle] commit` in [`snek.toml`](/snek.toml) cannot be bumped past [`kixel-ai/rattle#56`](https://github.com/kixel-ai/rattle/pull/56) ahead of `rattle-ir` accepting `.relaxed`.
  - Rebuild and upload `stdlib-<sha>.tar.zst` bundles for every platform pinned in [`snek.toml`](/snek.toml) (`x86_64-linux`, `aarch64-linux`, and `aarch64-darwin` if pinned) at the `kixel-ai/rattle#56` commit, update `[rattle]` in [`snek.toml`](/snek.toml), and refresh MIR across the repo via `just mir --upload` (plus ARM64 helper rebuild under `nix develop .#llvm` with updated `helpers.sha256` per [`docs/proving.md`](/docs/proving.md#the-arm64-bundle)) once the translator changes below are in place.
  - Because `#56` may land on `kixel-ai/rattle` `main` before `#35` or `#39` (in which case this quest must land first to unblock the pin bump), the two sibling `#596` quests live in `## Related` rather than `## Required`. If this quest lands while [`/quest/m21/lower-codec-simd-and-masked-ops.md`](/quest/m21/lower-codec-simd-and-masked-ops.md) or [`/quest/m21/lower-crypto-simd-and-zeroize.md`](/quest/m21/lower-crypto-simd-and-zeroize.md) is still open, transfer `## Closes` for `#596` onto a remaining sibling quest (and omit `Closes #596` from this PR) rather than closing `#596` early.
- **MIR export, IR decoding, and shared middle-end (`rattle/mirtext`, `rattle-ir`, `rattle-lower`):**
  - Check `intrinsic_parts()` in [`rattle/mirtext/src/print.rt`](/rattle/mirtext/src/print.rt#L634-L652): atomic ops already format their ordering via `snake(order)` (so `Ordering::Relaxed` prints `.relaxed`), while `Fence` falls through to `other => (snake(other), Vec::new())`. If `kixel-ai/rattle#56` adds an ordering payload to `Intrinsic::Fence`, add an explicit `Intrinsic::Fence(order)` arm printing `fence.<order>` before running `just mir --upload`.
  - Add `Order::Relaxed` in [`rattle-ir/src/syntax.rs`](/rattle-ir/src/syntax.rs#L236-L273) and `"relaxed" => Order::Relaxed` in [`rattle-ir/src/words.rs`](/rattle-ir/src/words.rs#L157-L178). If `kixel-ai/rattle#56` adds ordered fences, change `Intrinsic::Fence` to carry `Order` (or `FenceOrder`) and parse `["fence", order]` in [`rattle-ir/src/words.rs`](/rattle-ir/src/words.rs#L159), keeping `.mir` text parsing/printing consistent.
  - Check [`rattle-lower/src/mono/effects.rs`](/rattle-lower/src/mono/effects.rs#L391-L396) and [`L556-L565`](/rattle-lower/src/mono/effects.rs#L556-L565) so `Order::Relaxed` atomics and (if updated) `Intrinsic::Fence(_)` retain `EffectFlags::NONE` and 64-bit atomic `Wide` classification.
- **Lowering in `mir2llvm`:**
  - Update `ordering()` in [`mir2llvm/src/intrinsic.rs`](/mir2llvm/src/intrinsic.rs#L13-L18) to map `Order::Relaxed => "monotonic"`, `Order::AcquireRelease => weakest`, `Order::SeqCst => "seq_cst"`.
  - Verify every call site in `Body::atomic()` ([`mir2llvm/src/intrinsic.rs`](/mir2llvm/src/intrinsic.rs#L466-L555)):
    - `AtomicLoad(Relaxed)` -> `load atomic ... monotonic`
    - `AtomicStore(Relaxed)` -> `store atomic ... monotonic`
    - `Swap(Relaxed)` -> `atomicrmw xchg ... monotonic`
    - `Fetch(op, Relaxed)` -> `atomicrmw <op> ... monotonic`
    - `CompareExchange(Relaxed)` ([`L507-L513`](/mir2llvm/src/intrinsic.rs#L507-L513)) -> `cmpxchg ... monotonic monotonic` (crucial: LLVM forbids failure ordering stronger than success ordering, so both success and failure must be `monotonic` for `Relaxed`, `acq_rel`/`acquire` for `AcquireRelease`, and `seq_cst`/`seq_cst` for `SeqCst`).
  - Handle `AtomicBool::fetch_nand` in `Body::atomic()`: [`mir2llvm/src/intrinsic.rs`](/mir2llvm/src/intrinsic.rs#L529) currently matches `(Binary::BitNand, _, Some(_))` and refuses `Kind::Bool` (where `sign` is `None`, unlike `mir2rs/src/body.rs:1685`). Do **not** emit a raw `atomicrmw nand` on the stored `i8` (which produces `0xfe`/`0xff` outside `{0, 1}`); lower `bool` `fetch_nand` safely via a `cmpxchg` loop (or masked equivalence) that preserves the `{0, 1}` representation invariant, and validate it in `mir2llvm-tv`.
  - If `kixel-ai/rattle#56` adds ordered `Fence`, update [`mir2llvm/src/intrinsic.rs`](/mir2llvm/src/intrinsic.rs#L220-L223) to emit `fence acquire` / `fence release` / `fence acq_rel` / `fence seq_cst` and explicitly refuse `fence monotonic` (which is invalid LLVM IR).
  - Verify `wasm32` single-threaded lowering of `monotonic` 32-bit atomics (64-bit atomics remain refused on `wasm32` at [`mir2llvm/src/intrinsic.rs`](/mir2llvm/src/intrinsic.rs#L479-L484)).
- **Lowering in `mir2rs`:**
  - Update `ordering()` in [`mir2rs/src/body.rs`](/mir2rs/src/body.rs#L1801-L1807) to map `Order::Relaxed => "Relaxed"`, verifying all call sites at [`mir2rs/src/body.rs`](/mir2rs/src/body.rs#L1640-L1704) emit valid Rust `Ordering` arguments (specifically `compare_exchange(..., Relaxed, Relaxed)` so failure ordering is never stronger than success ordering, and `core::sync::atomic::fence(...)` if ordered fences are added, refusing `Ordering::Relaxed` on `fence`).
- **Translation validation in `mir2llvm-tv`:**
  - Add `Order::Monotonic` to `llvm::Order` ([`mir2llvm-tv/src/llvm.rs`](/mir2llvm-tv/src/llvm.rs#L116)) and `"monotonic" => Order::Monotonic` in `order()` ([`mir2llvm-tv/src/llvm.rs`](/mir2llvm-tv/src/llvm.rs#L667-L675)).
  - Update `order` mapping, `Intrinsic::Fence`, and `CompareExchange` success/failure ordering checks in [`mir2llvm-tv/src/lockstep.rs`](/mir2llvm-tv/src/lockstep.rs#L1580-L1589) and [`L1649-L1725`](/mir2llvm-tv/src/lockstep.rs#L1649-L1725) so `mir2llvm-tv` accepts exact `monotonic` matches (and ordered `fence` if added) and rejects weaker or invalid `cmpxchg` failure orderings.
- **Documentation updates:**
  - Update [`docs/mir2rs.md`](/docs/mir2rs.md#what-the-translator-covers) (line 208) and [`rattle/GUIDE.md`](/rattle/GUIDE.md#sharing-without-a-lock) (line 249) + [`Pitfalls`](/rattle/GUIDE.md#pitfalls) (line 392) to remove the outdated statements that Rattle `Relaxed` acts as `Acquire`/`Release`/`AcqRel`.
- **End-to-end verification (proven vs tested):**
  - **Proven:** 64-bit Rattle MIR memory-model soundness of `Ordering::Relaxed` and direct `fetch_*` contracts in `core::sync::atomic` (proved in `kixel-ai/rattle`).
  - **Tested only:** [`rattle/mirtext`](/rattle/mirtext) (unproved per [`docs/proving.md`](/docs/proving.md#the-package-of-a-crate)) and everything from `rattle-ir` on:
    1. Differential parity tests in `mir2llvm` and `mir2rs` against Rattle's MIR interpreter covering `Relaxed` load/store/swap/cmpxchg/fetch, ordered fences (if added), and `core`'s newly direct `fetch_{and,or,xor,nand,min,max}` across signed/unsigned integer atomics (`u8..u64`, `i8..i64`, `usize`, `isize`, `bool` including `AtomicBool::fetch_nand`, and `AtomicPtr` where applicable) on x86-64, AArch64, and 32-bit `wasm32`.
    2. LLVM IR / AArch64 codegen checks verifying `Relaxed` lowers to `monotonic` (avoiding spurious `ldar`/`stlr` fences on AArch64) and `core::sync::atomic::fetch_{and,or,xor,nand,min,max}` lower to direct `atomicrmw` without CAS retry loops (with safe `{0, 1}`-preserving lowering for `AtomicBool::fetch_nand`).
    3. `mir2llvm-tv` tests covering `monotonic` atomics, `cmpxchg monotonic monotonic`, `AtomicBool::fetch_nand`, ordered fences (if added), and negative tests catching mismatched ordering.
    4. Full `just ci` (`nix develop --command quest gate just ci`).

## Waiting

- kixel-ai/rattle: `quest/m2/relaxed-atomics-and-direct-rmw.md` ([`kixel-ai/rattle#56`](https://github.com/kixel-ai/rattle/pull/56)) lands on `kixel-ai/rattle` `main`. Check `gh pr view 56 --repo kixel-ai/rattle --json state,mergeCommit` (the `snek.toml` pin bump and `stdlib` bundle rebuild are part of this quest's Plan so `rattle-ir` accepts `.relaxed` atomics in existing in-tree crates at the same commit).

## Closes

- [mir2llvm & mir2rs: lower new Rattle MIR ops (codec SIMD, AES/SHA-512, zeroize_bytes, Relaxed/RMW atomics)](https://github.com/kixel-ai/rattle2/issues/596)

## Related

- [Lower codec SIMD MIR ops and masked vector loads/stores in mir2llvm and mir2rs](/quest/m21/lower-codec-simd-and-masked-ops.md) - sibling `#596` MIR-lowering quest (transfer `## Closes #596` if this quest lands first)
- [Lower crypto SIMD (AES, SHA-512) and zeroize_bytes in mir2llvm and mir2rs](/quest/m21/lower-crypto-simd-and-zeroize.md) - sibling `#596` MIR-lowering quest (transfer `## Closes #596` if this quest lands first)

## Hosts

- linux
- x86_64 - runs x86-64/`wasm32` parity and `mir2llvm-tv`
- aarch64 - verifies AArch64 relaxed codegen (`monotonic` without spurious `ldar`/`stlr`) and direct `atomicrmw` parity
