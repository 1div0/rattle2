# Tools in Rattle and closing the chain of proofs

## Goal

Fewer things to trust between a contract and what runs: move `snek`'s trimmed 6-crate certificate-checking kernel (`snek_key`, `snek_ledger`, `snek_plan`, `snek_schedule`, `snek_builds`, `snek_standing`, plus proven `declares_foreign` and `modules::of_program`) to a native Rattle runner (`snek-runner`) behind the untrusted Rust planner. (Translation validation of `mir2llvm` is done, and replaced the `wasm2lean` leaf proofs; see [README.md](/docs/mir2llvm.md#each-function-against-its-mir). `mir2wasm` soundness is done for functions without floats; see [its summary](/docs/mir2wasmgc.md#a-compiler-written-in-rattle).)

## Plan

- **Keep proven, SMT-validated, and tested claims strictly apart.** Rattle/AnTT proves 64-bit MIR; `mir2llvm` translation validation SMT-validates `MIR → -O0 LLVM IR` (leaving `opt`, `llc`, `crossing.rs` C ABI, and `runtime.c` tested). Never add them up into a single claim. For `wasm32` [the boundary](/docs/mir2llvm.md#what-is-validated-for-wasm32) is:
  - **Proven:** only the 64-bit MIR. 32-bit `core`/`alloc`/`std` await [`kixel-ai/rattle#11`](https://github.com/kixel-ai/rattle/issues/11).
  - **SMT-validated:** `MIR → -O0 wasm32 LLVM IR` under 32-bit checked-overflow refinement: defined executions agree, and strict overflows trap via `llvm.trap` without prior UB. It assumes that MIR faults at no index, memory access or value, as proven for 64 bits.
  - **Tested only:** `wasm32.c`, `opt`, `llc`, `wasm-ld`, `wasm-opt`, `web.mjs`, the JS/TS wrappers, and the Node/Bun/Chromium runs.
- **Harden the TCB boundary and translation validation:** close verified soundness/UB/safety bugs across `snek_standing`, `snek_builds`, `rattle-ir`, `mir2rs`, `mir2llvm`, `native`, and `stand-ins`, eliminate fragile LLVM IR text-rewriting passes in `mir2llvm`, and make `mir2llvm-tv` failures diagnosable without weakening its independent allowlist.
- `mir2rs` stays the one backend that ships for native code until [`mir2llvm`](/docs/mir2llvm.md#what-it-lacks-for-a-binding) can carry the bindings.
