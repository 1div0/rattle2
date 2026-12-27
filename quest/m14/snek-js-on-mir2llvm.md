# [M] Switch snek js from mir2wasmgc to mir2llvm's wasm32 target

## Goal

`snek js` builds its packages by `mir2llvm::web` for `wasm32-unknown-unknown`, and `mir2wasmgc` is deleted.

Non-goals: validating wasm32 with `mir2llvm-tv` ([#569](https://github.com/kixel-ai/rattle2/issues/569)), and proving Rattle's library for 32 bits ([kixel-ai/rattle#11](https://github.com/kixel-ai/rattle/issues/11)).

## Plan

**Recommended by [the spike](/docs/mir2llvm.md#for-the-web), and the maintainer hasn't accepted it yet.** At `-Oz` packages of the same exports are 24% to 56% smaller, and MoQ's five larger cores 1.6 to 5.1 times as fast. In exchange nobody collects a handle that JavaScript forgets. Keeping `mir2wasmgc` retires this quest instead.

- **Toolchain:** `snek js` needs `opt`, `llc`, `clang` with wasm32 and `wasm-ld` of LLVM 23.1.6, and Binaryen 133, on each host that builds a package. Only the `.#llvm` shell has `wasm-ld` now.
- **`snek/src/js.rs`:** call `mir2llvm::web::{Source, Built}`, with the exports that `Source::read_web` picks today, and with `--size` or its opposite for the level.
- **`--copy-report` and `--fail-on-copy`:** delete both. A call lends a region as it is, so there is no copy left to list.
- **Callers:** look through `parity/js`, `ffi/` and MoQ's `js/*` adapters for handles that nobody disposes of, and use `using`, `dispose` or `arena`.
- **Delete** `mir2wasmgc`, but move what `mir2llvm` shares first: `tests/run`, `tests/web.mjs`, `tests/replay.mjs`, `tests/consumer.mts` and the benchmark. Then [`wasmgc-subtype-enums.md`](/quest/m14/wasmgc-subtype-enums.md) and [`wasmgc-soundness-and-refusals.md`](/quest/m14/wasmgc-soundness-and-refusals.md) go too, and [#173](https://github.com/kixel-ai/rattle2/issues/173) moves here: `read` and `write` of `moq_wire` take 44 kB gzipped before any split.
- **Verification:** only the 64-bit MIR is **proven**. The translator, its checks at 32 bits, the runtime, LLVM, Binaryen and the binding are **tested**, by the replay in Node, Bun and headless Chromium.

## Closes

- [snek js: switch from mir2wasmgc to mir2llvm's wasm32 target](https://github.com/kixel-ai/rattle2/issues/568)

## Hosts

- linux - builds packages and runs the engines
- macos - `mini`, for JS engine checks
