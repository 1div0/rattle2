# [M] Switch snek js from mir2wasmgc to mir2llvm's wasm32 target

## Goal

`snek js` builds its packages by `mir2llvm::web` for `wasm32-unknown-unknown`, and `mir2wasmgc` is deleted.

Non-goals: validating wasm32 with `mir2llvm-tv` ([#569](https://github.com/kixel-ai/rattle2/issues/569)), and proving Rattle's library for 32 bits ([kixel-ai/rattle#11](https://github.com/kixel-ai/rattle/issues/11)).

## Plan

Decided 2026-12-27 (maintainer, [on #558](https://github.com/kixel-ai/rattle2/pull/558#issuecomment-8133626148)):
- ✅ Switch `snek js` from `mir2wasmgc` to `mir2llvm`'s `wasm32` target, as [the spike](/docs/mir2llvm.md#for-the-web) recommends. At `-Oz` packages of the same exports are 24% to 56% smaller, and MoQ's five larger cores 1.6 to 5.1 times as fast. In exchange JavaScript disposes of handles itself (`using`, `dispose` or a synchronous `arena()`), linear memory never shrinks, and LLVM 23, `wasm-ld` and Binaryen 133 come from Nix or `PATH`. `wasm32` starts tested only, by [`VISION.md`](/VISION.md), so [#569](https://github.com/kixel-ai/rattle2/issues/569) blocks nothing (rejected: keeping `mir2wasmgc`; keeping both backends).

Implementation:
- **Refusals first:** check each crate that `mir2wasmgc` builds against [what `mir2llvm` refuses at 32 bits](/docs/mir2llvm.md#what-it-refuses-at-32-bits), above all remainders of an `f32` or `f64`, `mul_add`, `Atomic<u64>` and casts from floats to 128 bits, and an export that takes a slice of `usize`, as `expect` of `moq_jitter`. Whatever a package needs gets support here before the switch.
- **Toolchain:** add `opt`, `llc`, `clang` and `wasm-ld` of `llvmPackages_23` to [`nix/shells/default.nix`](/nix/shells/default.nix), which has Binaryen 133 already. Only the `.#llvm` shell has them now. Wrap the shipped `snek` with them too, in [`snek/package.nix`](/snek/package.nix), and set `MIR2LLVM_CLANG` to the unwrapped `clang` in both, as `nix/shells/llvm.nix` does. Run `snek js` from the package with nothing else on `PATH`, as `just ci` doesn't. An LLVM for hosts without Nix is out of scope until somebody needs it.
  - `MIR2LLVM_CLANG` in the default shell stops [`rattle/test.sh`](/rattle/test.sh#L10) and [`rattle/test_migrate.sh`](/rattle/test_migrate.sh#L7) from switching to `.#llvm` off x86-64, where they need `ld.lld`: add it to the default shell too, or update those guards.
- **`snek/src/js.rs`:** call `mir2llvm::web::{Source, Built}`, with the exports that `Source::read_web` picks today, and with `--size` or its opposite for the level. `Source::read` finds a crate's `.rt` files only in the folders above it, so a downstream crate that uses `record`, `interpret` or an `[external]` dependency would fail. Have `snek` find those that it bundles or pins, check their hashes, and pass the texts to `Source::new`. Test it from another repository.
- **`--copy-report` and `--fail-on-copy`:** remove both. A call lends a region as it is, so there is no copy left to list.
- **Callers:** look through [`parity/js`](/parity/js), [`ffi/`](/ffi) and the `js/*` adapters of `moq-dev/moq` for handles that nobody disposes of, and use `using`, `dispose` or `arena`. One is [`cores.ts`](/parity/js/cores.ts#L51-L59), which leaves the parts of a `split` when the write fails. Measure the peak memory of each too, as a block never goes back to the engine.
- **Delete** `mir2wasmgc` in the same PR, with no second backend to fall back on, but move what `mir2llvm` shares first: `tests/run`, `tests/web.mjs`, `tests/replay.mjs`, `tests/consumer.mts` and the benchmark. Update all that `git grep mir2wasmgc` finds, such as the paths inside `sed` patterns in [`snek-ffi/javascript`](/snek-ffi/javascript), [`VISION.md`](/VISION.md) and the docs. Then [`wasmgc-subtype-enums.md`](/quest/m14/wasmgc-subtype-enums.md) and [`wasmgc-soundness-and-refusals.md`](/quest/m14/wasmgc-soundness-and-refusals.md) go too.
- **`moq_wire` by message:** [#173](https://github.com/kixel-ai/rattle2/issues/173) moves here from `wasmgc-subtype-enums.md`, with its limit of 40 kB gzipped for lite-07. The spike measured `read` and `write` alone at `-Oz`: 44 kB of WebAssembly, and 58 kB with all files that a page loads. Measure lite-07 again, and if all its files are over the limit, export a function for each message that a player needs, beside `read` and `write`. The PR closes #173 either way.
- **Verification:** only the 64-bit MIR is **proven**. The translator, its checks at 32 bits, the runtime, LLVM, Binaryen and the binding are **tested**, by the replay in Node, Bun and headless Chromium. `just ci` passes.

## Closes

- [snek js: switch from mir2wasmgc to mir2llvm's wasm32 target](https://github.com/kixel-ai/rattle2/issues/568)

## Hosts

- linux - builds packages and runs the engines
- macos - `mini`, for JS engine checks
