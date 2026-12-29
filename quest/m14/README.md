# snek js: proven cores for the web

## Goal

`snek js` compiles Rattle's MIR into compact, tree-shakeable `wasm32` packages with `mir2llvm`, replacing `rust2-ts` and `rust2`'s WebAssembly path so web packages share the same LLVM backend as native bindings.

Non-goals include readable generated output, translating Rust, and browser APIs, which stay in handwritten TypeScript.

## Plan

- **Why MIR makes it small:** its control flow is already `block`, `loop`, `cond` and `exit`. There are no lifetimes, unwinding or async operations, and Rattle proves the 64-bit MIR contracts. The web target uses linear memory with explicit handles and regions.
- **What is proven and what is tested:** Rattle proves the input MIR. `mir2llvm`, its wasm32 runtime and glue, LLVM, Binaryen, and the JavaScript engines are tested only.
- **One standard library and one module:** `snek js` joins the app's crates into one wasm32 module. Values use the shared `Vec`, `String`, map and handle representation. JavaScript must dispose of handles or use a synchronous arena, and byte regions are lent without hidden copies.
- **MoQ:** `moq` replaced its `0.23` `rust2-wasm` plan with `snek js` and handwritten TypeScript browser I/O adapters ([moq-dev/moq#13782](https://github.com/moq-dev/moq/issues/13782)). Rust-only `moq-auth` graduation is independent of the web package ([moq-dev/moq#13783](https://github.com/moq-dev/moq/issues/13783#issuecomment-8126317129)).
- **Decision:** the `mir2llvm -> wasm32` spike won. At `-Oz`, packages are 23% to 56% smaller and the five larger MoQ cores are 1.6 to 5.1 times as fast as the former WebAssembly GC backend. The cutover is complete in the web backend documented [here](/docs/mir2llvm.md#for-the-web). `wasm32` remains tested only until 32-bit translation validation and Rattle's 32-bit library proof exist.
- **Previous decisions:** the deleted TypeScript backend preceded the former WebAssembly GC spike. Both are historical and no longer buildable here.

Decided 2026-12-28 (maintainer, `/quest-import` for [#649](https://github.com/kixel-ai/snek/issues/649)): ✅ reframe away from a bespoke auto-unpacking columnar-record ABI (preserving the 2026-12-24 explicit-copy decision in [`quest/m13/README.md`](/quest/m13/README.md)) and generalize `snek-ts`, `mir2llvm/web.mjs`, and `snek-ffi/src/native/native.mjs` from `u8`-only `Uint8Array` to matching JS TypedArrays for `copyOut`, `copyIn`, and zero-copy `view()` on all fixed-width numeric lists (excluding `bool`, `u128`/`i128`, and word-sized `usize`/`isize`) in [`js-typed-array-numeric-lists.md`](/quest/m14/js-typed-array-numeric-lists.md), deferring native N-API `napi_create_typedarray` in `.rt` glue until [`/quest/m13/spike-direct-mir2llvm-ffi.md`](/quest/m13/spike-direct-mir2llvm-ffi.md) settles (rejected: keeping `view()` `Uint8Array`-only; N-API `.rt` glue churn before `spike-direct-mir2llvm-ffi` settles; bespoke columnar-record auto-unpacking ABI; closing #649).
