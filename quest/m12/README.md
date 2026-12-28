# Tools in Rattle and closing the chain of proofs

## Goal

Fewer things to trust between a contract and what runs: keep `snek`'s trimmed 6-crate certificate-checking kernel (`snek_key`, `snek_ledger`, `snek_plan`, `snek_schedule`, `snek_builds`, `snek_standing`, plus proven `declares_foreign` and `modules::of_program`) running as `snek-runner` behind the untrusted Rust planner, and close the practical verification gaps across the `MIR -> LLVM` pipeline (`mir2llvm-tv` target/feature/multi-unit/shim/float/shipping-crate coverage, a bounded two-tier differential MIR fuzzer, `snek tv`, and moving pure `wasm32.c` logic into proven Rattle) without making CI expensive.

Non-goals: validating LLVM's `opt -O3` passes with Alive2 (empirically dropped in `17ec06edbe`: pinned nixpkgs Alive2 `21.0` cannot parse LLVM `23.1.6` IR, fails on `-O3` IPO, and times out/OOMs on leaves), certifying LLVM's `llc` machine-code backend, writing manual Lean proofs (`wasm2lean`, deleted), or rewriting OS syscall/`malloc`/futex wrappers in `runtime.c`/`hosted.c`.

## Plan

- **Keep proven, SMT-validated, and tested claims strictly apart.** Rattle/AnTT proves 64-bit MIR; `mir2llvm-tv` SMT-validates `MIR → -O0 LLVM IR` (leaving `opt`, `llc`, `lld`, `wasm-opt`, `mirtext`, and C OS shims tested). Never add them up into a single claim. For `wasm32` [the boundary](/docs/mir2llvm.md#what-is-validated-for-wasm32) is:
  - **Proven:** only the 64-bit MIR. 32-bit `core`/`alloc`/`std` await [`kixel-ai/rattle#11`](https://github.com/kixel-ai/rattle/issues/11).
  - **SMT-validated:** `MIR → -O0 wasm32 LLVM IR` under 32-bit checked-overflow refinement: defined executions agree, and strict overflows trap via `llvm.trap` without prior UB. It assumes that MIR faults at no index, memory access or value, as proven for 64 bits.
  - **Tested only:** remaining Wasm C shim, `opt`, `llc`, `wasm-ld`, `wasm-opt`, `web.mjs`, and the Node/Bun/Chromium runs.
- **Close high-value `MIR -> LLVM` verification gaps with bounded CI cost (Decided 2026-12-28, maintainer, `/quest-plan`):**
  - ✅ Expand `mir2llvm-tv` across shipping targets (`aarch64-linux`, Darwin/Android/Windows triples), CPU feature lowerings, `units.rs` multi-CGU splitting, `crossing.rs` C `Binding` and `web.rs` export shims + layout metadata, bit-exact `QF_FP` floats + raw-pointer atomic fetch, and remaining shipping crates, plus expose an optional `snek tv` CLI for graduated external repos (keeping `just ci` cheap via representative target/feature checks, `QF_FP` only on float-bearing goals, and path-scoped heavy gates).
  - ✅ Add a bounded two-tier differential MIR fuzzer (fast seeded `.mir` fuzzer in `just ci` comparing `mir2llvm -O0/-O3` vs `mir2rs` + `mir2llvm-tv`, plus a bounded Linux `.rt -> mirtext -> interpret` fuzzer covering the unproved `mirtext`/`rattle-ir` seam and post-`opt` codegen).
  - ✅ Move pure `wasm32.c` logic (remaining 128-bit helpers, `mir2llvm_compare_bytes`, and allocator/arena state machine) into proven Rattle crates following `mir2llvm_wide`, keeping `python.rs`/`node.rs` static tables and `runtime.c`/`hosted.c` OS wrappers tested-only.
- **Harden the TCB boundary and translation validation:** close verified soundness/UB/safety bugs across `snek_standing`, `snek_builds`, `rattle-ir`, `mir2rs`, `mir2llvm`, `native`, and `stand-ins`, eliminate fragile LLVM IR text-rewriting passes in `mir2llvm`, and make `mir2llvm-tv` failures diagnosable without weakening its independent allowlist.
- `mir2rs` stays the one backend that ships for Rust callers while [`mir2llvm`](/docs/mir2llvm.md#what-it-lacks-for-a-binding) carries native FFI and web bindings.
