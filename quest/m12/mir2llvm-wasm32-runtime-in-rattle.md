# [M] Move wasm32.c 128-bit helpers, byte comparison, and allocator logic into proven Rattle

## Goal

Shrink the unproved C runtime surface in [`mir2llvm/src/wasm32.c`](/mir2llvm/src/wasm32.c) (328 LOC) following the [`rattle/mir2llvm_wide`](/rattle/mir2llvm_wide) + [`mir2llvm/src/libcall.rs`](/mir2llvm/src/libcall.rs) precedent:

1. **Remaining 128-bit helpers in [`rattle/mir2llvm_wide`](/rattle/mir2llvm_wide):** move `__multi3`, `__muloti4`, `__ashlti3`, `__lshrti3`, and `__ashrti3` ([`mir2llvm/src/wasm32.c:262-328`](/mir2llvm/src/wasm32.c#L262-L328)) into `rattle/mir2llvm_wide` using 32-bit-limb wrapping arithmetic (never strict/checked `u64` multiply, which `llc` on `wasm32` expands into a recursive `__multi3` call!), prove panic freedom, totality, and exact 128-bit arithmetic/shift/overflow specs in AnTT, refresh the embedded `mir2llvm/src/mir2llvm_wide.rpkg.json` (verified by [`mir2llvm/tests/translate.rs:1843`](/mir2llvm/tests/translate.rs#L1843)), ensure `wasm32` always offers the `wide` object inside `--start-lib` (or updates `needs_wide`), and validate them with `mir2llvm-tv` on `x86_64-linux` and `wasm32`.
2. **Pure byte comparison & sans-IO allocator/arena core in proven Rattle:** move `mir2llvm_compare_bytes` ([`wasm32.c:234-260`](/mir2llvm/src/wasm32.c#L234-L260)) and the pure size-class, alignment-padding, free-list, and arena state-machine logic (`class_of`, `with_room`, size-class rounding, monotonic bump/free-list/arena save-restore invariants from [`wasm32.c:57-230`](/mir2llvm/src/wasm32.c#L57-L230)) into a proven Rattle crate (`rattle/mir2llvm_wasm_rt`), using a **sans-IO step interface** (returning "grow by N pages" to the tiny ~30–50 LOC C shim rather than calling a foreign C import, which [`mir2llvm/src/lib.rs:212-219`](/mir2llvm/src/lib.rs#L212-L219) refuses on `wasm32`), emitting LLVM `"no-builtins"` so `opt` never folds `compare_bytes` into a recursive `memcmp` call.
3. **Preserve `.wasm` size and speed:** keep gzipped `.wasm` bundle sizes within noise of current baselines (`just llvm-web` / `just web-bench`), pass all randomized allocator/arena model tests in [`mir2llvm/tests/web.rs`](/mir2llvm/tests/web.rs), and verify in disassembly that no runtime/libcall helper calls itself recursively.

Non-goals: rewriting OS syscall / `malloc` / `posix_memalign` / futex wrappers in [`mir2llvm/src/runtime.c`](/mir2llvm/src/runtime.c) or [`hosted.c`](/mir2llvm/src/hosted.c) (thin libc/OS bindings where Rattle cannot remove the C boundary), adding foreign C imports to `Target::Wasm32`, or claiming a 32-bit Rattle proof before [`kixel-ai/rattle#11`](https://github.com/kixel-ai/rattle/issues/11) lands.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`; refined in PR `#630` review):
- ✅ Move pure `wasm32.c` logic (the 5 remaining 128-bit helpers, `mir2llvm_compare_bytes`, and the sans-IO size-class/free-list/arena allocator core) into proven Rattle crates while leaving `runtime.c`/`hosted.c` OS wrappers in C and keeping a minimal ~30–50 LOC C shim for Wasm memory intrinsics (rejected: leaving all 328 lines of `wasm32.c` in unproved C; attempting to rewrite libc/futex OS wrappers in `runtime.c`; adding foreign C imports on `wasm32`).

Implementation steps:

1. **Extend [`rattle/mir2llvm_wide`](/rattle/mir2llvm_wide) with the 5 remaining 128-bit helpers (non-recursive on `wasm32`):**
   - Implement and prove `__multi3`, `__muloti4`, `__ashlti3`, `__lshrti3`, and `__ashrti3` in `rattle/mir2llvm_wide`:
     - **Self-recursion hazard:** on `wasm32`, a strict `u64 * u64` lowers to `llvm.umul.with.overflow.i64`, which `llc` expands into a call to `__multi3`. Implement `__multi3` and `__muloti4` strictly with `wrapping_mul` on zero-extended 32-bit limbs (mirroring `wasm32.c:272-298`), and implement shifts with 64-bit word shifts only.
   - Add an `Options::no_builtins` flag in [`mir2llvm/src/emit.rs:305-326`](/mir2llvm/src/emit.rs#L305-L326) (emitting `"no-builtins"` in `attributes #0`, allowlisted in [`mir2llvm-tv/src/llvm.rs:1173`](/mir2llvm-tv/src/llvm.rs#L1173)) for runtime/libcall helper modules so LLVM never rewrites loops or arithmetic back into `memcmp`/`__multi3` calls (matching `-fno-builtin` in [`mir2llvm/src/web/package.rs:145`](/mir2llvm/src/web/package.rs#L145)).
   - Prove panic freedom, `#[total]`, and exact functional contracts in `specs/` + `proofs/` via `just mir --upload mir2llvm_wide`; refresh [`mir2llvm/src/mir2llvm_wide.rpkg.json`](/mir2llvm/src/mir2llvm_wide.rpkg.json) and extend `NAMES` in [`mir2llvm/src/libcall.rs:12-24`](/mir2llvm/src/libcall.rs#L12-L24) (handling `__muloti4`'s `*mut i32` overflow out-pointer cleanly in `libcall.rs`).
   - Update [`mir2llvm/src/web/package.rs:84-92`](/mir2llvm/src/web/package.rs#L84-L92) so `wasm32` **always** offers the `wide` object inside `wasm-ld`'s `--start-lib ... --end-lib` archive (where unreferenced helpers cost 0 bytes, avoiding missing-symbol link failures when a module uses checked `u64` multiply or `i128` shift without a 128-bit division or float cast that sets `needs_wide` in [`mir2llvm/src/code.rs`](/mir2llvm/src/code.rs#L508)).
   - Delete `__multi3`..`__ashrti3` from [`mir2llvm/src/wasm32.c:262-328`](/mir2llvm/src/wasm32.c#L262-L328) and verify `mir2llvm-tv` validates all 15 exports of `rattle/mir2llvm_wide` on both `linux-x64` and `wasm32`.

2. **Extract pure `wasm32` sans-IO allocator/arena logic & `mir2llvm_compare_bytes` into proven Rattle (`rattle/mir2llvm_wasm_rt`):**
   - Write and prove the pure allocator math, byte comparator, and state-machine contracts (using explicit `u32` sizes/classes/offsets so `wasm32` lowering is exact and trap-free):
     - `class_of(size: u32) -> (u32, u32)`: `class < CLASSES`, `whole >= max(size, LEAST)`, `whole % LEAST == 0`, `size <= MOST` monotonicity and no overflow.
     - `with_room(size: u32, align: u32) -> Option<u32>`: exact overflow-safe padded size for over-aligned blocks.
     - `compare_bytes` (`mir2llvm_compare_bytes` / `memcmp` / `bcmp`): panic-free, `#[total]`, exact lexicographic ordering on byte slices (returning `0` on empty slices even with null pointers), compiled with `no_builtins: true`.
     - **Sans-IO free-list + bump + arena core (zero foreign C imports on `wasm32`):** Rattle functions take allocator state + current memory `end` and return either the allocated pointer/success OR a `Grow { pages: u32 }` request to the ~30–50 LOC C shim, which runs `__builtin_wasm_memory_size`/`__builtin_wasm_memory_grow` (with `__heap_base` init and `__builtin_trap` on abort), updates `end`, and retries once. Prove live-block accounting, alignment invariants, and arena nesting/restore safety in AnTT.
   - Embed the verified `.rpkg.json` in `mir2llvm` with the same hash-check test pattern as `mir2llvm_wide.rpkg.json` ([`mir2llvm/tests/translate.rs:1843`](/mir2llvm/tests/translate.rs#L1843)), link it in [`mir2llvm/src/web/package.rs`](/mir2llvm/src/web/package.rs), and add `rattle/mir2llvm_wasm_rt` to [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml).

3. **Non-recursion check, verification & trust-boundary documentation:**
   - Add a test inspecting the linked `.wasm` (or `.o` relocation/call graph) asserting that none of `__multi3`, `__muloti4`, `__ashlti3`, `__lshrti3`, `__ashrti3`, `mir2llvm_compare_bytes`, `memcmp`, or `bcmp` calls itself or triggers an unexpected libcall.
   - Run `just prove mir2llvm_wide mir2llvm_wasm_rt` on Linux, `just tv`, `just llvm-web` (all Node/Bun/Chromium replays + randomized allocator model tests + 128-bit operator tests), and `just web-bench` (confirming no meaningful `.wasm` gzip size regression).
   - Update [`docs/mir2llvm.md`](/docs/mir2llvm.md#for-the-web) and [`docs/catalog.md`](/docs/catalog.md) (`just docs`), keeping claims strictly separated:
     - **Proven (Rattle/AnTT):** 64-bit MIR of `mir2llvm_wide` and `mir2llvm_wasm_rt` (explicit `u32` arithmetic).
     - **SMT-validated (`mir2llvm-tv`):** `-O0` `wasm32` LLVM IR of both crates under 32-bit checked-overflow refinement.
     - **Tested only:** the remaining ~30–50 LOC Wasm C shim (`__builtin_wasm_memory_*`/`__heap_base`/`__builtin_trap`), `libcall.rs` wrappers, `opt`/`llc`/`wasm-ld`/`wasm-opt`, and JS runtime runs.

## Related

- [Validate C Binding (crossing.rs) and web (web.rs) export shims in mir2llvm-tv](/quest/m12/mir2llvm-tv-crossing-and-web-shims.md) - validates the `web.rs` wrapper layer above `wasm32.c`
- [Validate raw-pointer atomic fetch and add UF float negative controls in mir2llvm-tv](/quest/m12/mir2llvm-tv-ptr-atomics-and-float-controls.md) - adds UF float controls covering `mir2llvm_wide`'s float helpers
- [`kixel-ai/rattle#11`](https://github.com/kixel-ai/rattle/issues/11) - upstream 32-bit `core`/`alloc`/`std` proofs

## Hosts

- linux - proves `rattle/mir2llvm_wide` and `rattle/mir2llvm_wasm_rt` with Rattle, runs `just mir --upload`, `just tv`, and `just llvm-web`
