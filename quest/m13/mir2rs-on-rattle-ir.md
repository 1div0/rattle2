# [M] Migrate mir2rs onto rattle-ir's shared middle-end and sever snek-ffi from mir2rs

## Goal

Once `m9/graduate` finishes Slice #1 `crates.io` graduation, migrate [`mir2rs`](/mir2rs) onto `rattle-ir`'s frozen width-independent `MonoProgram`, three-target `LayoutTable` (`Bits32Align4`, `Bits32Align8`, `Bits64`), structural IR deduplication, `EffectTable`, and `ExportSchema` — deleting `mir2rs`'s duplicated monomorphizer, full-emitter `tables` retry loop (`mir2rs/src/emit.rs`), text-rewriting item deduplication in `mir2rs/src/fold.rs` (keeping only Rust-specific statement line maps and AVX2 clone dispatch), and `mir2rs/src/api.rs`, and severing `snek-ffi`'s `Cargo.toml` dependency on `mir2rs` so all three backends (`mir2rs`, `mir2llvm`, `snek-ffi`) are thin stateless emitters over `&LoweredUnit`.

Non-goals: changing the public Rust API generated for any crate, relaxing 32-bit checked-arithmetic safety, or degrading `wasm32` size or AVX2/native benchmark performance.

## Plan

Decided 2026-12-25: ✅ hold off on migrating `mir2rs`'s middle-end onto `rattle-lower` while `m9/graduate` stabilizes `crates.io` materialization, then migrate `mir2rs` onto `rattle-lower::mono` + `ExportSchema` + `EffectTable` and sever `snek-ffi` from `mir2rs` so no second monomorphizer or duplicate API IR survives long-term (rejected: refactoring `mir2rs`'s middle-end mid-graduation; leaving `mir2rs` permanently on its own middle-end). Decided 2026-12-27 (maintainer, `/quest-plan`): ✅ [`/quest/m9/mir2rs-32bit-x86-and-big-endian.md`](/quest/m9/mir2rs-32bit-x86-and-big-endian.md) is exempt from this hold and lands directly in `m9` as a targeted layout/portability change.

- **Consume frozen `&LoweredUnit` in [`mir2rs`](/mir2rs):**
  - Keep `MonoProgram` width-independent (`Usize`, `Isize`, `RawPtr`, `NonNull` preserved) and query `LoweredUnit::layouts` for all target layouts (`Bits32Align4`, `Bits32Align8`, and `Bits64`, preserving [`/quest/m9/mir2rs-32bit-x86-and-big-endian.md`](/quest/m9/mir2rs-32bit-x86-and-big-endian.md)) to emit target-generic `const` layout blocks.
  - Delete `mir2rs/src/emit.rs`'s `loop {}` emitter restart on newly discovered vtables (vtable fixpoint and `DispatchPlan` are already closed in `MonoProgram`), `Purpose`/`Method`/`Dispatch`/`Names<K>` duplicates, and `has_vectors` tracking (read `EffectFlags::USES_SIMD` from `EffectTable` instead).
  - Replace the `\u{1}` token-rewriting item deduplication—as well as the `\u{2}` (`STATEMENT`) and `\u{3}` (`CALL`) in-band control-character protocols and `self.functions[&new]` index panic—in [`mir2rs/src/fold.rs`](/mir2rs/src/fold.rs) with `rattle-ir`'s IR-level structural deduplication on `MonoType`/`MonoFunc` plus structured statement-line and AVX2-dispatch records (and enrich `"no export that could use AVX2 or FMA"` to list which vector-using functions did not reach an export).
  - Drive [`mir2rs/src/boundary.rs`](/mir2rs/src/boundary.rs), [`mir2rs/src/library.rs`](/mir2rs/src/library.rs), and [`mir2rs/src/surface.rs`](/mir2rs/src/surface.rs) directly from `LoweredUnit::exports` (`ExportSchema`) and `rattle-ir`'s opt-in safe-boundary refusal checks, deleting [`mir2rs/src/api.rs`](/mir2rs/src/api.rs) and redundant `is_same`/`Kind` re-derivation.
  - Depend on `rattle-lower` from `mir2rs` (keeping WasmGC pointer analysis in `mir2wasmgc`), add `rattle-lower/**` to `[tests.crates]`, `[tests.emit]`, and `[tests.ffi]` in [`quest.toml`](/quest.toml), and (if `packaging-and-rpkg-compat` has already added `SNEK_TRANSLATOR_DIGEST` in `snek/build.rs`) add `../rattle-lower/{Cargo.toml,src}` to its digest walk.
  - Keep three soundness rules and their tests: `rt::{copy_bytes, copy_bytes_nonoverlapping, fill_bytes}` take null for no bytes, a `&` is lent by `__ref_into_mir` without a second owner ([`mir2rs/tests/lent.rs`](/mir2rs/tests/lent.rs)), and a pointer to a function leads to its one `#[inline(never)]` entry in both AVX2 sets and in optimized builds (`Emitter::address`, [`mir2rs/tests/sets.rs`](/mir2rs/tests/sets.rs)).
- **Sever [`snek-ffi`](/snek-ffi) from `mir2rs`:**
  - Switch [`snek-ffi/src/collect.rs`](/snek-ffi/src/collect.rs) onto `rattle_lower::export::ExportSchema` (guaranteed identical to what `mir2rs` emits because both read the same `ExportSchema`), deleting `snek-ffi`'s duplicated `is_exact` helper and its redundant second `rattle_lower::mono::lower()` pass.
  - Move what `snek-ffi` still reads by `mir2rs::Library::read` into its sole caller [`snek/src/ffi.rs`](/snek/src/ffi.rs) (which already depends on `mir2rs`), then remove `mir2rs` from `snek-ffi/Cargo.toml` and confirm `cargo tree -p snek-ffi` has zero dependency on `mir2rs`.
- **Proven vs tested & verification:**
  - **Proven** by Rattle: only the input MIR (64-bit `core`/`alloc`). Everything in `mir2rs` and `snek-ffi` is **tested only**.
  - Run full `just ci` (`host`, `asan`, `wasm32`, `armv7`, `simd`, `avx2`, `snek-ffi`, `snek-ffi-c`, `snek-ffi-libraries`, `snek-ffi-python`), `just miri`, `just mir2rs-corpus`, and `mir2rs/tests/refuse.rs`, verifying byte-identical `api.json` locks.
  - Run `just size` (`moq_wire`, `moq_route`, `rangemap`, `wait`, `slab`) and `just rs-bench` confirming zero `wasm32` bundle-size or instruction-count regressions.

## Required

- [Retire kodecs_h265 and rbsp shadow ports after kodecs graduation](/quest/m9/graduate/retire-kodecs-h265.md) - waits until Slice #1 `m9/graduate` settles `crates.io` materialization before refactoring `mir2rs`

## Related

- [Support 32-bit x86 Linux/Android and big-endian targets in mir2rs](/quest/m9/mir2rs-32bit-x86-and-big-endian.md) - preserve its 3-way target layout (`Bits32Align4`/`Bits32Align8`/`Bits64`) and big-endian support when migrating `mir2rs` onto `rattle-lower`

## Hosts

- linux - runs from fetched MIR on `azure-arm`, `fedora`, or `desktop`
- macos - `mini`, for the same checks
