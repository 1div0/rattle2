# Straight to TypeScript

**We had this and deleted it**, for [WebAssembly GC](https://github.com/kixel-ai/snek/blob/7788aba7d/docs/mir2wasmgc.md#straight-to-webassembly-gc), which [wasm32](mir2llvm.md#for-the-web) then replaced. [`mir2js`](https://github.com/kixel-ai/snek/tree/264951c51/mir2js) translated a crate's MIR to strict TypeScript, with no WebAssembly, and all of [MoQ's cores](#moqs-cores-in-typescript). Its output was only tested, against Rattle's interpreter and `mir2rs`, and nothing shipped it.

**Why it went:** it was good for small code and bad for MoQ's cores.

- **Small code was small, and fast enough.** `varint` and [`comb`](https://github.com/kixel-ai/snek/tree/11b69a72d/rattle/comb), Opus's pitch filter, took 37% and 18% of the bytes of `mir2rs`'s WebAssembly. Reading a varint was no slower than handwritten JavaScript, though three times slower than WebAssembly.
- **Large crates were neither.** `moq_wire` and `moq_auth` were twice as large as from the WebAssembly GC backend or more, and took 17 times as long or more, [as measured](https://github.com/kixel-ai/snek/blob/7788aba7d/docs/mir2wasmgc.md#sizes-and-times). `moq_route` was [14.7 MB of TypeScript](https://github.com/kixel-ai/snek/issues/390) before a bundler had it.
- **Loops over samples were far off:** `comb` took 5 times as long as WebAssembly in V8, and [a filterbank of AAC](https://github.com/kixel-ai/snek/blob/70d23f4322736171a484aa692c43f1f4241a4123/rattle/aac_bits_spike/README.md#on-the-web) 240 times.
- **Its boundary had holes.** An export trusted what it got: [a slice could overlap a `&mut`, and a `&str` could be no UTF-8](https://github.com/kixel-ai/snek/issues/370). The proof takes both for granted. The [wasm32 binding](mir2llvm.md#for-the-web) checks both.

**What it taught us**, for whoever writes a backend for memory with types:

- **MIR's pointers have no type.** The WebAssembly GC backend kept the type inference and the separate arrays for map keys and values that `mir2js` used.
- **64-bit integers were the cost.** JavaScript has no fast one, so each operator looked at both sides, unless the MIR said that the number stays below 2^53. Those ranges made `comb` 3.5 times as fast and reading a varint twice, and left hashing at 280 ns in place of 12.
- **Functions that give several values** did so in a new array, which is most of what a map's call took.
- **One runtime for all packages** let a `Vec` go from one into another as it was, and five crates on one page took 6% less by it.

## MoQ's cores in TypeScript

Whole packages, minified and gzipped, with their runtime, [as measured then](https://github.com/kixel-ai/snek/commit/c16d2c8a99f5f8f8eaea7fcb184a0598331bfb50):

| | Exports | Bytes | without its maps |
|---|---|---|---|
| `slab` | 37 | 29,793 | |
| `moq_mux_core` | 74 | 54,856 | 41,367 |
| `moq_auth` | 47 | 107,807 | 98,666 |
| `moq_track` | 82 | 239,837 | 187,400 |
| `qmux` | 54 | 275,137 | 191,162 |
| `moq_wire` | 44 | 602,271 | 538,507 |
| `moq_route` | 60 | 782,692 | 367,283 |

Rattle's own `BTreeMap` was 3 to 18 times slower there than the B-tree that rust2 has for TypeScript, and `moq_route` had 74 copies of it, one for each layout of a key and a value.
