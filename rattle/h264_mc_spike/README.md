# An H.264 decoder's kernels

<!-- proven: h264_cabac_spike -->
| Claim | How we know |
|---|---|
| [`h264_mc_spike` and `h264_cabac_spike`](#an-h264-decoders-kernels), H.264's motion compensation with `Simd` and its CABAC engine, never panic or go out of bounds. The first gives what the standard's equations say, and a decision of the second gives the bin, context and range of its tables | **Proven** by Rattle, about their MIR, [in detail](#an-h264-decoders-kernels). Which `codIOffset` follows a decision, and the values of `bypass` and `exp_golomb`, are only **tested** |
<!-- /proven -->

A spike of whether Rattle can hold the decoder of [`kodecs-h264`](https://github.com/moq-dev/kodecs/tree/e42b779facce8d9442ea578d11028d198cffe6a3/kodecs-h264/src/decode), by its two hardest loops. [`h264_mc_spike`](src/main.rt) predicts blocks of luma and chroma with `Simd`, and [`h264_cabac_spike`](../h264_cabac_spike/src/engine.rt) is the arithmetic decoder. Neither has `unsafe`. There is no slice, macroblock or deblocking around them.

| Claim | How we know |
|---|---|
| Every function of both ends, and none panics, overflows or reads or writes out of bounds, whatever the arguments and bytes | **Proven** by Rattle, for `usize` of 32 and 64 bits. The standard library below it is only proven for x86-64 Linux |
| Luma and chroma give exactly [the standard's equations](specs/Lib.antt) (8.4.2.2, for all sizes and fractions, put or averaged), and write nothing else. The kernels with vectors and those of one sample at a time have the same contract, so they are equal, and take the same blocks. `chroma_pair` gives for Cb and Cr what `chroma` gives for each | **Proven** |
| A CABAC decision gives the bin, the next context and the range of [tables 9-44 and 9-45](../h264_cabac_spike/specs/Lib.antt) | **Proven.** Which `codIOffset` comes next, and the values of `bypass` and `exp_golomb`, are **tested** |
| `codIRange` is 256 to 511 and above `codIOffset` between any two bins. A decision takes at most 7 bits to renormalize, and a bypass bin 1 | **Proven** |
| After `terminate` gives 1 there is no engine to decode with, until a new one starts, as after an `I_PCM` | Checked by the types of Rattle's compiler: it takes the engine, which has no copies, and gives one back only for a 0 |
| Both answer as kodecs' own do | **Tested** by `just parity h264_mc_spike h264_cabac_spike`, on 100,000 random blocks with each of kodecs' sets of kernels, its scalar one included, and on 100,000 random scripts of bins |
| kodecs-h264 decodes the same with our engine in it | **Tested** by [`just h264-cabac release`](../../generated/h264_cabac_spike/kodecs.sh): its unit tests, and all 99 conformance streams of ITU-T H.264.1. The modes `debug` and `asan` test it so, too. For that, kodecs borrows the engine where it copied its own |

**The Rust is tested**, not proven: it gives what Rattle's interpreter and kodecs recorded in debug, release, AddressSanitizer, wasm32 and armv7, and the kernels also with SSE2, AVX2, NEON, `simd128` and no vectors. Miri takes some of the inputs. Once, those tests saw each of six mistakes planted in the translator.

Port over kodecs' `unsafe` intrinsics or assembly, so below 1 is faster. Each is a geometric mean over fractions:

| | SSE2, instructions | SSE2, time | AVX2, instructions | AVX2, time | NEON, time |
|---|---|---|---|---|---|
| Luma, 16 wide | 0.73 | 0.89 | 0.96 | 0.89 | 1.04 |
| Luma, 8 wide | 0.75 | 0.88 | 0.71 | 0.91 | 1.09 |
| Luma, 4 wide | 0.80 | 0.93 | 0.87 | 1.03 | 1.10 |
| Chroma, both planes, 8 / 4 / 2 wide | 0.66 / 0.66 / 0.70 | 0.81 / 0.76 / 0.76 | 1.11 / 1.26 / 1.33 | 1.28 / 1.38 / 1.21 | 1.54 / 1.12 / 1.33 |
| CABAC: decisions | 1.00 | 1.01 | | | 1.00 |
| CABAC: bypass bins | 0.87 | 0.98 | | | 0.98 |
| CABAC: both, with `terminate` | 0.87 | 0.87 | | | 0.61 |

`just rs-bench h264_mc_spike h264_cabac_spike` repeats them, and `--wall` takes the time: here on a shared x86-64 desktop, the least of two runs, and on a shared Neoverse V3, where two runs differed by under 2% for most. AVX2 is beside what kodecs picks there, its assembly for 16-wide luma. For chroma, kodecs' SSE2 column is safe Rust that LLVM vectorizes, as it has no SSE2 kernel. CABAC has no vectors, so its first two columns are plain x86-64. On wasm32 with `simd128`, in wasmtime, kodecs has no kernels by hand. Beside its safe Rust, motion takes 0.84 of the time, from 0.49 for luma down to 2.4 for a copy, and CABAC 1.07. None of this is a threshold.

- **A clamp to bytes and a mean of bytes are an instruction each.** The kernels write `cast` of `simd_max(0).simd_min(255)` and `(a + b + 1) >> 1` of widened bytes. [`mir2rs`](../../mir2rs/src/fuse.rs) finds these by what the functions that they call do, not by their names, and writes `packuswb`, `sqxtun` (`sqshrun` after a shift) or `i8x16.narrow_i16x8_u`, and `pavgb`, `urhadd` or `i8x16.avgr_u`. Any other bounds, constants or order, or a local that changes in between, stays as it is. That it is the same is **tested**, not proven.
- **What that and `chroma_pair` changed**, as the geometric mean of the time of all 27 cases over kodecs', before and after: 1.14 and 0.98 on AVX2, 1.00 and 0.88 on SSE2, 1.29 and 1.10 on NEON, and 0.90 and 0.84 on `simd128`.
- **`chroma_pair` filters both planes in one vector**, as kodecs does, and takes 0.41 to 0.61 times as long as two calls of `chroma` on AVX2. At 8 wide on NEON it has nothing to win, since a plane fills a register, and it takes 1.05 times as long. kodecs is still ahead there, as it keeps the row above in bytes and ours in 16 bits, and on AVX2, where it has `maddubs`.
- **NEON's helpers are written in halves**, since LLVM merges `vmovn_u16` with a shift before it, which it doesn't do with `vuzp1q_u8`, and drops a half that nothing uses, which `vrhaddq_u8` had it clear first. It still makes one `uzp1` or `urhadd` of two halves.
- **The order in which chroma sums its four products matters by up to 10% on NEON**, not the 60% that kodecs saw with intrinsics. Of seven orders, the three that add up a row and then add a product at a time to that sum, as ours does, took 4.18 to 4.31 µs for 256 blocks of 8 by 8, and the others 4.55 to 4.61. One of those is one of the three with the operands of each `+` swapped. At widths 4 and 2 they are within 5%.
- **A multiplication by 4 stands for `<< 2`**: `mir2rs` checks the shift of each lane, and on AVX2 that wasn't inlined.
