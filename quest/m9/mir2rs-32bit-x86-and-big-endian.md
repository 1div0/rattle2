# [M] Support 32-bit x86 Linux/Android and big-endian targets in mir2rs

## Goal

Remove `mir2rs`'s little-endian and `wasm32`/`arm` target allowlist so generated Rust crates (such as `kodecs-h265`, `kodecs-vaapi`, `rbsp`, and `moq-*`) build and run correctly on 32-bit and 64-bit Rust targets — including 32-bit x86 Linux/Android (`i686-unknown-linux-gnu`, `i686-unknown-linux-musl`, `i686-linux-android`, where `align_of::<u64>() == align_of::<f64>() == 4`), other 32-bit little-endian targets (`i686-pc-windows-msvc`, `riscv32`, `mipsel`), and big-endian targets (`s390x`, `powerpc64`, `powerpc`, `mips`, `aarch64_be`) — while keeping `&[u64]`, `&[f64]`, `Vec<u64>`, `Vec<f64>`, and `#[repr(C)]` plain structs zero-copy everywhere and keeping zero overhead on 64-bit targets.

Explicit compile-time refusals remain where the target cannot preserve MIR semantics:
- 32-bit x86 targets without SSE2 (such as `i586-unknown-linux-gnu`), where x87 extended precision can double-round `f32`/`f64` results differently from Rattle's interpreter;
- crates that emit 64-bit atomics (`AtomicU64`/`AtomicI64`, e.g. `boundary` and `fanout`) on targets where `AtomicU64` is absent (`mips`, `powerpc`, `riscv32`) or requires stricter alignment than `u64` (`i686` Linux/Android);
- crates pinned to `#![targets("x86_64-linux")]` (e.g. `spike`) off 64-bit little-endian targets.

Non-goals: adding 32-bit x86 or big-endian targets to `mir2llvm` / `snek ffi`, supporting x87-only 32-bit x86 (`i586`), proving Rattle's 32-bit `core`/`alloc` (tracked in [`kixel-ai/rattle#11`](https://github.com/kixel-ai/rattle/issues/11)), relaxing 32-bit checked-arithmetic aborts, or adding `qemu-user` emulation to CI.

## Plan

Decided 2026-12-27 (maintainer, `/quest-plan`):
- ✅ Support both all 32-bit little-endian targets (including 32-bit x86 Linux/Android with 4-byte `u64`/`f64` alignment) and big-endian targets in `mir2rs`, verified via Miri on `i686-unknown-linux-gnu` and `s390x-unknown-linux-gnu` (rejected: 32-bit little-endian only; keeping the current `64-bit LE / wasm32 / arm` allowlist).
- ✅ Land as an independent ready quest in `m9` without gating [`/quest/m19/release-snek-v0-3-0.md`](/quest/m19/release-snek-v0-3-0.md) or blocking [`moq-dev/kodecs#642`](https://github.com/moq-dev/kodecs/pull/642) — riding into `snek-v0.3.0` if ready, otherwise `snek-v0.3.1` (rejected: gating `snek-v0.3.0` on it; waiting for [`/quest/m13/mir2rs-on-rattle-ir.md`](/quest/m13/mir2rs-on-rattle-ir.md)).

### 1. Three-way target layout for 4-byte `u64`/`f64` alignment (`rattle-ir`, `rattle-lower`, `mir2rs`, `mir2rs-rt`)

Rattle's formal target model (`Target.antt`) already parameterizes integer/float alignment by `int_max_align`. Model the three Rust target layouts directly rather than over-aligning `u64`/`f64` with `Aligned8`, so `&[u64]`, `&[f64]`, `Vec<u64>`, `Vec<f64>`, and `#[repr(C)]` plain structs with `u64`/`f64` fields stay zero-copy on 32-bit x86 Linux/Android:

- **`rattle-ir` & `rattle-lower`:**
  - Extend [`rattle-ir/src/layout.rs`](/rattle-ir/src/layout.rs) (`Width` or a sibling `TargetLayout` / `Abi` parameter) with a third 32-bit layout where `pointer = 4` and 8-byte scalars (`u64`, `i64`, `f64`, `MaybeNan<f64>`) have alignment `4`, while `u128`/`i128` keep alignment `16` (matching `rt::Aligned16`, since `mir2rs` already over-aligns 128-bit integers in MIR structs/locals and does not treat `u128`/`i128` as `is_exact` at the Rust boundary). Verify `tag_size` and `with_tag_in_front` handle 8-byte tags with 4-byte alignment cleanly.
  - Extend [`rattle-lower/src/mono/table.rs`](/rattle-lower/src/mono/table.rs) (`LayoutTable`) to store the third layout too so [`/quest/m13/mir2rs-on-rattle-ir.md`](/quest/m13/mir2rs-on-rattle-ir.md) preserves it without re-work.
- **`mir2rs` & `mir2rs-rt`:**
  - Update [`mir2rs/src/emit.rs`](/mir2rs/src/emit.rs), [`mir2rs/src/body.rs`](/mir2rs/src/body.rs), [`mir2rs/src/boundary.rs`](/mir2rs/src/boundary.rs), [`mir2rs/src/surface.rs`](/mir2rs/src/surface.rs), and [`mir2rs/src/api.rs`](/mir2rs/src/api.rs) to compute `[narrow4, narrow8, wide]` layouts and emit compact `const` selectors (`rt::pick` / `by_layout` folding to a literal when all three match, a 2-way `size_of::<usize>() == 4` check when `narrow4 == narrow8`, or a 3-way check on `size_of::<usize>()` and `align_of::<u64>()` only for types whose layout actually depends on `align_of::<u64>()`).
  - Keep zero extra generated code and zero runtime cost on 64-bit targets (`const fn` selection folds completely at compile time).
  - Update `Constant::Static` non-zero offset checks (`emit.rs`) to refuse only the layouts that differ from `Bits64` — emitting the plain literal offset when `narrow4 == narrow8 == wide`, a new `rt::only_align8(offset)` check (`assert!(align_of::<u64>() == 8, ...)`) when `narrow8 == wide && narrow4 != wide` (so `wasm32` and `armv7` keep building), and `rt::only_wide(offset)` when `narrow8 != wide`. Update `Intrinsic::Transmute` size checks (`body.rs`) to emit `rt::transmute` when all three layouts match `from.size == to.size` and `rt::transmute_or_abort` otherwise.
  - Guard 64-bit atomic intrinsics (`AtomicU64`/`AtomicI64` in [`mir2rs/src/body.rs`](/mir2rs/src/body.rs)): emit a compile-time assertion `assert!(align_of::<u64>() == align_of::<core::sync::atomic::AtomicU64>(), ...)` at 64-bit atomic call sites so crates that do not use 64-bit atomics (e.g. `kodecs-h265`, `rbsp`, `moq_wire`, `slab`, `wire_simd`) build cleanly on `i686-linux`/`i686-android`/`mips`/`powerpc`/`riscv32`, while crates that use `AtomicU64`/`AtomicI64` (`boundary`, `fanout`) fail loudly at compile time instead of invoking misaligned `AtomicU64::from_ptr` UB.
  - Replace the hardcoded target guard in [`mir2rs/src/lib.rs`](/mir2rs/src/lib.rs) (`compile_error!` + `check_layout::<u64>(8, 8)` / `check_layout::<f64>(8, 8)`) with:
    - `#[cfg(not(any(target_pointer_width = "32", target_pointer_width = "64")))]` `compile_error!(...)`;
    - `#[cfg(all(target_arch = "x86", not(target_feature = "sse2")))]` `compile_error!(...)` to reject x87-only targets (`i586`) where extended-precision float rounding can disagree with Rattle (`i686-unknown-linux-gnu`, `i686-unknown-linux-musl`, `i686-linux-android`, and `i686-pc-windows-msvc` all enable `sse2` by default);
    - `const` layout assertions checking `size_of::<u64>() == 8`, `size_of::<f64>() == 8`, `align_of::<u64>() == align_of::<f64>()`, and `(size_of::<usize>(), align_of::<u64>())` in `{(8, 8), (4, 8), (4, 4)}`.

### 2. Big-endian target support (`mir2rs`, `mir2rs-rt`)

Rattle's own `core` already checks `transmute::<[u8; 2], u16>([1u8, 0u8]) == 1` in `num/bits.rt`, `slice/loading.rt`, and `simd/bytes.rt` and falls back to shift-based `gather`/`scatter` paths on big-endian, and `num/endian.rt` defines `to_ne_bytes`/`to_be` by specification (`little_endian` / `swap_bytes`), so target-independent MIR already agrees across endiannesses.

- **Guard little-endian-only intrinsics and targets:**
  - In [`mir2rs-rt/src/simd.rs`](/mir2rs-rt/src/simd.rs), gate `aarch64` NEON (`target_arch = "aarch64"`), the `aarch64` `shuffle` fast path, and the `aarch64` `bits_in` `u128::from_le_bytes` fast path on `target_endian = "little"` so `aarch64_be` falls back cleanly to portable scalar loops.
  - In [`mir2rs-rt/src/rt.rs`](/mir2rs-rt/src/rt.rs), gate `product_arm`, `sha256_rounds_arm`, `sha256_schedule_arm`, and Linux `aarch64` raw futex syscalls on `target_endian = "little"` so `aarch64_be` uses the scalar and portable `std` `sleepers` paths.
  - In [`mir2rs/src/boundary.rs`](/mir2rs/src/boundary.rs) (`target_check`), require `all(target_pointer_width = "64", target_endian = "little")` for crates pinned to `#![targets("x86_64-linux")]`, and keep [`snek/src/testing/verdict.rs`](/snek/src/testing/verdict.rs) tests aligned with the refusal message.
- **Audit big-endian soundness across `mir2rs` and `mir2rs-rt`:**
  - Verify enum tag reads/writes (`rt::put_tag`, `rt::tag`), niche packing, `rt::transmute`, `Constant::Bytes`, `Blob`, and scalar SIMD fallback loops have no little-endian assumptions.

### 3. Verification & docs

- **Proven vs tested:** Rattle's proof covers only the 64-bit MIR (`core`/`alloc` are not yet proven for 32-bit; [`kixel-ai/rattle#11`](https://github.com/kixel-ai/rattle/issues/11)). All `mir2rs`/`mir2rs-rt` changes, 32-bit layouts, and big-endian execution are **tested only**; 32-bit `.strict` arithmetic remains checked and aborts on overflow.
- **Miri cross-target testing (no `qemu-user` or special hardware):**
  - Run `cargo +nightly miri test` with `--target i686-unknown-linux-gnu` (32-bit LE, 4-byte `u64`/`f64` alignment) against `mir2rs-rt` and representative crates without 64-bit atomics (`kodecs_h265` if still in tree, `rbsp`, `moq_wire`, `slab`, `wire_simd`), and with `--target s390x-unknown-linux-gnu` (64-bit BE) against those same crates plus `boundary`, alongside focused `mir2rs` tests covering:
    - `#[repr(C)]` plain structs with `u64`/`f64`, `&[u64]`/`&[f64]`, `Vec<u64>`/`Vec<f64>`, enums with `u64`/`f64` payloads and niches, `Constant::Static` non-zero offsets with `u64`, and `u128` fields on `i686-unknown-linux-gnu` (without 64-bit atomics);
    - integer byte conversions (`to_le_bytes`, `from_le_bytes`, `to_be_bytes`, `from_be_bytes`), `Simd::to_le_bytes`/`from_le_bytes`, enum tags/niches, and `transmute` on `s390x-unknown-linux-gnu`;
    - compile-time refusal of `#![targets("x86_64-linux")]` (`spike`) on `s390x` and `i686`, compile-time refusal of `AtomicU64` (`boundary` or a dedicated fixture) on `i686`, and compile-time refusal of x87-only `x86` without `sse2`.
  - Wire a fast, cached Miri portability check into `snek` / `just miri` so regressions are caught without bloating default CI wall time: `mir2rs-rt`, `moq_wire`, `slab`, and the dedicated `mir2rs` portability tests on both `i686-unknown-linux-gnu` and `s390x-unknown-linux-gnu` (plus `boundary` on `s390x-unknown-linux-gnu`).
- **Regression & size checks:** Run `just ci`, `just mir2rs-corpus`, and `just size` confirming zero `wasm32` size or 64-bit performance regressions.
- **Documentation:** Update [`docs/mir2rs.md`](/docs/mir2rs.md), [`docs/testing.md`](/docs/testing.md), and [`quest/README.md`](/quest/README.md) to reflect full 32/64-bit and big-endian `mir2rs` support and what is tested on `i686` and `s390x`. Once released in `snek`, file a follow-up issue in `moq-dev/kodecs` (if not already updated) to bump `snek` and drop the 32-bit x86 / big-endian restriction from `kodecs-h265`'s README.

## Related

- [Graduate kodecs-h265 and rbsp from rattle2 as native Rattle (`moq-dev/kodecs#642`)](https://github.com/moq-dev/kodecs/pull/642) - prompted adding 32-bit x86 Linux/Android and big-endian support in `mir2rs`
- [Migrate mir2rs onto rattle-ir's shared middle-end and sever snek-ffi from mir2rs](/quest/m13/mir2rs-on-rattle-ir.md) - must preserve the 3-way `LayoutTable` and big-endian support when migrating `mir2rs` onto `rattle-lower`
- [Release snek-v0.3.0 with macOS proving and universal LLVM backend fallback](/quest/m19/release-snek-v0-3-0.md) - ships this change if landed first, otherwise `snek-v0.3.1`
- [`kixel-ai/rattle#11`](https://github.com/kixel-ai/rattle/issues/11) - upstream 32-bit `core`/`alloc`/`std` proofs

## Hosts

- linux - runs `just ci` and Miri cross-target checks (`i686-unknown-linux-gnu`, `s390x-unknown-linux-gnu`) from fetched MIR
- macos - same checks via fetched MIR and Miri
