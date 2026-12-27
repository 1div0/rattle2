# [M] Spike mir2llvm to wasm32 to replace mir2wasmgc

## Goal

Prototype a `wasm32-unknown-unknown` target in [`mir2llvm`](/mir2llvm) (lowering 64-bit-proven MIR to 32-bit LLVM IR with checked `.strict` arithmetic trapping on overflow, compiled via `opt`/`llc`/`wasm-ld`) paired with a minimal linear-memory arena/handle JS wrapper reusing [`snek-ts`](/snek-ts), and measure gzipped bundle size, runtime speed, and full-MIR coverage (`HashMap`, `dyn`, `moq_auth`, `moq_wire`, `moq_route`, `moq_track`, `qmux`) head-to-head against `mir2wasmgc` and `mir2rs` `wasm32` to make a go/no-go decision on replacing `mir2wasmgc` as `snek js`'s backend.

Non-goals: deleting `mir2wasmgc` in this PR (follows in a dedicated cutover quest if the spike wins), shipping 32-bit Rattle `core`/`alloc` proofs (tracked separately in [`kixel-ai/rattle#11`](https://github.com/kixel-ai/rattle/issues/11)), or building a `snek js` npm packager.

## Plan

Decided 2026-12-27 (maintainer, `/quest-plan`):
- ✅ Spike `mir2llvm -> wasm32` (evaluating convergence onto the single LLVM backend — SMT-validated by `mir2llvm-tv` on x86-64 Linux only while `wasm32` starts tested only — with checked 32-bit `.strict` ops over `rattle-lower`'s `Width::Bits32` layouts + JS arena/handle wrapper) to evaluate replacing `mir2wasmgc`, while freezing new `mir2wasmgc` feature work ([`wasmgc-subtype-enums.md`](/quest/m14/wasmgc-subtype-enums.md)) and decoupling `rs/moq-auth` Rust graduation from `js/auth` ([`moq-dev/moq#13783`](https://github.com/moq-dev/moq/issues/13783)) (rejected: switching `snek js` directly to `mir2rs -> wasm32` with `rustc` in the web path; continuing `mir2wasmgc` feature expansion un-frozen).

Implementation & evaluation steps:

- **32-bit `wasm32` target in [`mir2llvm`](/mir2llvm):**
  - Add `Target::Wasm32` (`wasm32-unknown-unknown`, 32-bit `usize`/`isize`/pointers queried from `rattle-lower`'s `Width::Bits32` `LayoutTable`, keeping existing 64-bit targets unchanged).
  - Because pinned Rattle `core`/`alloc` proofs are 64-bit only until [`kixel-ai/rattle#11`](https://github.com/kixel-ai/rattle/issues/11) lands, lower `.strict` arithmetic and divisor/shift invariants on `Target::Wasm32` to checked ops that trap (`llvm.trap`) on overflow/out-of-range — matching `mir2rs`'s safe 32-bit rule and never emitting unchecked UB assumptions on 32-bit.
  - Refuse 64-bit-only MIR assumptions loudly by name so `Target::Wasm32` never silently truncates or miscomputes: refuse `usize`/`isize` constants and statics that do not fit 32 bits (matching `mir2rs/src/ops.rs:387`), refuse 64-bit-only items flagged by `rattle-lower`'s `Wide::needs_64_bits`, and refuse reachable uses of `core`'s hardcoded 64-bit `usize::BITS` and 8-byte `usize::to_le_bytes` (per [what the 32-bit spike found](/docs/proving.md#the-standard-library-at-32-bits) and [`kixel-ai/rattle#11`](https://github.com/kixel-ai/rattle/issues/11)).
  - Refuse unsupported web constructs loudly by name (threads, `Wait`/`Wake`, `asm fn`, Linux syscalls) while preserving full `mir2llvm` support for `HashMap`, `dyn`, function pointers, and `i128`/`u128` (no `instead.mir` replacements).
- **Minimal `wasm32` runtime & JS arena/handle wrapper:**
  - Provide a tiny freestanding `wasm32` runtime (compact bump/arena or `dlmalloc`/walloc allocator + `abort` -> `llvm.trap`) compiled with `clang --target=wasm32-unknown-unknown` and linked with `wasm-ld --no-entry --gc-sections`, plus `wasm-opt -Oz` / `-O3` comparison.
  - Reuse [`snek-ts`](/snek-ts) for TypeScript declarations and expose a minimal JS wrapper supporting explicit handle disposal and zero-copy linear-memory byte slices (`Uint8Array` views over reserved/arena regions, plus an arena-reset path for stateless request-scoped calls like `moq_auth`/`moq_wire`).
- **Parity, validation & head-to-head measurements:**
  - Replay Rattle's recorded interpreter cases in Node, Bun, and headless Chromium across `varint`, `comb`, `moq_auth`, `moq_wire`, `moq_route`, `moq_track`, and `qmux` (plus a `HashMap` + `dyn` case that `mir2wasmgc` refuses).
  - Document the exact `mir2llvm-tv` 32-bit validation delta (whether 32-bit `-O0` IR can be validated directly by `mir2llvm-tv` or what follow-up is needed).
  - Measure gzipped `.wasm` + JS runtime bytes (`-Oz` and `-O3`) and runtime latency (case suites + WebCodecs/streams frame loops) side-by-side against `mir2wasmgc` and `mir2rs` `wasm32`, and record the benchmark tables and explicit go/no-go recommendation in [`docs/mir2llvm.md`](/docs/mir2llvm.md).
- **Verification (proven vs tested):**
  - **Proven:** only the 64-bit Rattle MIR of each input crate.
  - **Tested only:** `mir2llvm` `Target::Wasm32`, checked 32-bit `.strict` lowering, the `wasm32` C runtime, `opt`/`llc`/`wasm-ld`/`wasm-opt`, the JS wrapper, and Node/Bun/Chromium parity and benchmarks.

## Related

- [`kixel-ai/rattle#11`](https://github.com/kixel-ai/rattle/issues/11) - unblocks 32-bit `core`/`alloc`/`std` proofs so `wasm32` can eventually drop checked-overflow traps
- [Lower WasmGC enums to subtype structs and U53 crossings](/quest/m14/wasmgc-subtype-enums.md) - frozen behind this spike; dropped if `mir2llvm -> wasm32` wins (transferring `#173` to `mir2llvm -> wasm32`)
- [Retire moq_auth shadow port after moq graduation](/quest/m14/retire-moq-auth.md) - `rs/moq-auth` graduates first; `js/auth` waits on this spike's decision

## Hosts

- linux - runs from fetched MIR on `azure-arm`, `fedora`, or `desktop`
- macos - `mini`, for JS engine checks
