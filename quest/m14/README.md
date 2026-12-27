# snek js: proven cores for the web

## Goal

`snek js` compiles Rattle's MIR into compact, tree-shakeable web packages of WebAssembly GC, by `mir2wasmgc`, replacing `rust2-ts` (about 50,000 lines on nightly `rustc`) and `rust2`'s WebAssembly so nothing here needs [rust2](https://github.com/kixel-ai/rust2).

Non-goals: readable output, translating Rust, and the browser's own APIs, which stay in handwritten TypeScript.

## Plan

- **Why MIR makes it small:** its control flow is already `block`, `loop`, `cond` and `exit`, which TypeScript and WasmGC have too. There are no lifetimes, no unwinding and no async, and Rattle proved that arithmetic doesn't overflow and that no index is out of bounds. What is hard is memory: MIR has untyped pointers, and managed web runtimes have none.
- **What is proven and what is tested:** Rattle proves the MIR. `mir2wasmgc`, its glue, and the engine are only tested.
- **One standard library and unified API:** what Rattle's `Vec`, `String`, and maps become is shared by every generated package, so a value of one goes to another as it is. [`snek js`](/docs/mir2wasmgc.md#straight-to-webassembly-gc) links the app’s crates in one WasmGC module. A caller gets these types and not JavaScript's own, by [the rule for `snek ffi`](/quest/m13/README.md) too. Decided 2026-12-24: ✅ translate Rattle's own and share them (rejected: JavaScript's arrays and strings in their place, and a copy in each package).
- **moq:** `moq` is replacing its `0.23` `rust2-wasm` plan with `snek js` plus thin handwritten TypeScript browser I/O adapters ([moq-dev/moq#13782](https://github.com/moq-dev/moq/issues/13782)), starting with `moq_auth` ([moq-dev/moq#13783](https://github.com/moq-dev/moq/issues/13783)).
- **WasmGC frozen pending `mir2llvm -> wasm32` spike:** WasmGC beat [TypeScript](/docs/mir2js.md#straight-to-typescript) (which was deleted), but [`docs/mir2wasmgc.md`](/docs/mir2wasmgc.md#sizes-and-times) shows WasmGC is still 3.5x–16x slower and up to 38% larger than `mir2rs` `wasm32`, refuses `HashMap` and `dyn`, relies on 12 unproved `instead.mir` replacements, and still requires hybrid linear memory (`RegionPool`). Decided 2026-12-27 (maintainer, `/quest-plan`): ✅ freeze new `mir2wasmgc` feature work ([`wasmgc-subtype-enums.md`](/quest/m14/wasmgc-subtype-enums.md)) and spike [`mir2llvm -> wasm32`](/quest/m14/mir2llvm-wasm32-spike.md) (checked 32-bit `.strict` ops over `rattle-lower` + JS arena/handle wrapper) to evaluate converging web onto the single SMT-validated LLVM backend, while decoupling `rs/moq-auth` Rust graduation from `js/auth` ([`moq-dev/moq#13783`](https://github.com/moq-dev/moq/issues/13783#issuecomment-8126317129)) (rejected: switching `snek js` directly to `mir2rs -> wasm32` with `rustc` in the web path; continuing WasmGC feature work un-frozen).
- **Previous web decisions (superseded as noted):** Decided 2026-12-26 (maintainer, `/quest-run`): ✅ pick `mir2wasmgc` over TypeScript and delete `mir2js` (rejected: keeping both). Decided 2026-12-23: ✅ go from MIR straight to TypeScript (later replaced by `mir2wasmgc`).
