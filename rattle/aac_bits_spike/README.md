# An AAC decoder's kernels

<!-- proven: aac_dsp_spike -->
| Claim | How we know |
|---|---|
| [`aac_bits_spike` and `aac_dsp_spike`](#an-aac-decoders-kernels), AAC's configs, headers and Huffman codes, and its filterbanks in `f32`, never panic or go out of bounds, and what is read is inside its limits | **Proven** by Rattle, about their MIR, [in detail](#an-aac-decoders-kernels). What the numbers are is only **tested** |
<!-- /proven -->

A spike of whether Rattle can hold the decoder that [`kodecs-aac`](https://github.com/moq-dev/kodecs/issues/556) would be, by its riskiest parts. [`aac_bits_spike`](src/main.rt) reads an `AudioSpecificConfig`, an ADTS header and Huffman-coded spectral lines. [`aac_dsp_spike`](../aac_dsp_spike/src/main.rt) has the filterbanks in `f32`: 1024 lines or eight times 128 to samples and back, with both windows, and the two banks around spectral band replication (SBR). Neither has `unsafe`, or allocates. There is no decoder around them.

They were written from ISO/IEC 14496-3 and `oxideav-aac` (MIT), which the tables of codes and of the filter came by way of. Nobody read the source of FFmpeg, FAAD2 or Symphonia for them. FFmpeg only ran beside them.

| Claim | How we know |
|---|---|
| Every function of both ends, and none panics, overflows or reads or writes out of bounds, whatever the arguments and bytes | **Proven** by Rattle, for `usize` of 32 and 64 bits. The standard library below it is only proven for x86-64 Linux |
| A config that is accepted has [1 to 8 channels, a core of at most 96 kHz, and an output at that rate or twice it](specs/Lib.antt). A header is inside its frame and the bytes given, and spectral lines end inside the bits | **Proven** |
| That a config, a header or a line is read as the standard says, and that any sample is right | **Tested** only. No contract speaks of it |
| The parsers read what oxideav-aac 0.2.0 does | **Tested** by `just parity aac_bits_spike`, on 100,000 random inputs of each kind once, and 20,000 by itself. It has a model of what ours refuses on purpose, as below |
| The filterbanks give the standard's sums | **Tested**, beside [those sums in `f64`](../../generated/aac_dsp_spike/tests/reference.rs) and `just parity aac_dsp_spike`, as [below](#how-exact-the-samples-are) |
| All targets give the same bits | **Tested**: what Rattle's interpreter answered comes out in debug, release, AddressSanitizer, wasm32 and armv7, with SSE2, AVX2, NEON, `simd128` and no vectors, and on a real Neoverse V3. `mir2wasmgc` gives the bits of `mir2rs`'s WebAssembly on the parsers' calls. To that end nothing fuses a multiplication and an addition |

Miri takes some of the inputs. Rattle refused each of nine mistakes that we planted in bounds and checks. Of a wrong sample it would say nothing: a wrong phase in the first draft was proven too, and only the sums in `f64` found it.

**The output is fixed by the config**, before the first frame, and `Config::accepts` refuses another that would change it. That takes two choices. A core of at most 24 kHz whose config doesn't speak of SBR comes out at twice its rate, as SBR may still be in its frames. A mono core that may have parametric stereo comes out as two channels. A config that MP4Box cut short by one bit counts as one with parametric stereo. Refused are frames of 960 samples, coupling channels, more than 8 channels, and object types but LC below SBR.

## How exact the samples are

The root of the mean square of all errors, and the largest one, both beside the root of the mean square of the exact numbers, on random frames:

| | Rms | Largest |
|---|---|---|
| 1024 or 8 × 128 lines to samples | 1.2e-7 | 4.3e-6 |
| SBR's 32-band analysis | 1.1e-7 | 2.7e-6 |
| SBR's 64-band synthesis | 1.2e-7 | 3.1e-6 |
| FFmpeg 9.0's long transform, windowed in `f64` | 1.1e-7 | 4.6e-6 |

[`just aac-vectors`](../../parity/aac/vectors.sh) puts all four kernels into oxideav-aac's decoder, whose own are in `f64`, and decodes nine conformance streams of ISO/IEC 14496-26 with both. That is 19 million samples of AAC-LC, SBR and parametric stereo. The largest rms error is 1.7e-8 of full scale and the largest single one 2.9e-7, where that standard allows 8.8e-6 and 6.1e-5. Beside the same `f64` decoder and not the standard's own reference samples, this says what our kernels add and not that a whole decoder conforms. On six of the nine, FFmpeg's decoder is as near, with an rms of at most 1.6e-8. On the other three it and oxideav-aac differ by far more than rounding, and we didn't look into why.

## How fast they are

Nanoseconds a call, which for the filterbanks is a frame of a channel:

| | x86-64: AVX2 | SSE2 | oxideav-aac | Neoverse V3: NEON | oxideav-aac | wasmtime: `simd128` | Scalar | oxideav-aac |
|---|---|---|---|---|---|---|---|---|
| 1024 lines to samples | 607 | 770 | 19,077 | 2,267 | 40,395 | 2,169 | 5,353 | 21,625 |
| 8 × 128 lines to samples | 659 | 737 | 17,669 | 2,073 | 37,320 | 2,080 | 4,800 | 21,528 |
| Samples to 1024 lines | 557 | 719 | 12,040 | 2,103 | 26,495 | 2,054 | 5,340 | 16,136 |
| SBR's analysis | 1,811 | 1,935 | 18,307 | 4,486 | 36,237 | 4,729 | 12,352 | 20,960 |
| SBR's synthesis | 2,850 | 3,116 | 44,086 | 8,716 | 111,110 | 9,660 | 24,145 | 54,715 |
| 1024 lines of book 3 (fours) | | 1,112 | 1,494 | 1,343 | 2,089 | | 1,265 | 2,925 |
| 1024 lines of book 7 (pairs) | | 2,073 | 2,515 | 2,891 | 3,937 | | 2,348 | 5,036 |
| 1024 lines of book 11 (escapes) | | 2,289 | 3,661 | 3,212 | 5,835 | | 2,567 | 7,162 |

`just rs-bench aac_dsp_spike aac_bits_spike --wall` repeats the first five columns: here on a shared desktop, and on a shared server by `just on azure-arm`. Those of wasmtime are the least of 200 samples. The parsers have no vectors.

- **oxideav-aac isn't a hard target.** It works in `f64`, allocates in each call and works its windows out again for each frame. Its last column is of the build with `simd128` for the filterbanks.
- **FFmpeg is.** Its long inverse transform alone, called through `libavutil`'s public interface, takes 414 ns on that desktop and 2,304 ns on that server. With a window and overlap in plain Rust, since FFmpeg's own aren't public, it takes 790 and 3,168 ns, beside our 607 and 2,267 with both. So we are about even on ARM, and FFmpeg may be ahead on AVX2. We didn't time its SBR banks or Huffman decoder, or `@moq/libav` in a browser.

## On the web

[`just aac-web`](../../parity/aac/web.py) compares scalar and `simd128` WebAssembly from `mir2rs` in Node and Bun. The [2026-12-25 spike](https://github.com/kixel-ai/rattle2/commit/bbcd7c6a12b7c1066acd64890be48066fbf4cc34) also measured [`mir2js`](../../docs/mir2js.md#straight-to-typescript) and pure WasmGC. The table preserves its gzipped bytes and nanoseconds per call in Node.

| | [`mir2rs`](../../mir2rs), `simd128` | Scalar | `mir2js` | [`mir2wasmgc`](../../mir2wasmgc) |
|---|---|---|---|---|
| Both crates | 38,177 | 43,306 | 64,759 | Refused |
| The parsers | 13,259 | 13,005 | 13,638 | 7,991 |
| 1024 lines to samples | 2,034 | 4,564 | 1,109,915 | Refused |
| SBR's analysis | 3,962 | 8,739 | 2,161,132 | Refused |
| SBR's synthesis | 6,850 | 16,540 | 4,357,916 | Refused |
| 1024 lines of book 7 | 3,271 | 3,264 | 112,612 | 7,191 |

Both crates are 75,942 bytes of WebAssembly before gzip, or 69,853 at `-Oz`. `@moq/libav`, FFmpeg for the web, is 2,084,709, but that is with Opus, containers and filters, and ours lacks most of a decoder. So this says that the kernels are no obstacle, and not how large `kodecs-aac` would be.

## What the backends refuse or do badly

- **`mir2js` took 540 to 640 times as long as `simd128` for a filterbank**, and 240 to 260 times as long as scalar WebAssembly. A vector was a JavaScript array of lanes, and each operation made another. The three filterbanks of a stereo HE-AAC stream would take about 35% of a core in Node, by these numbers. It was no way to ship them, and for the parsers it took 30 times as long.
- **`mir2js` had no translation for a shuffle or `swizzle`.** We write an array of the lanes instead, of which LLVM makes the same shuffles: the instructions on x86-64 stayed within 1.5%.
- **`mir2wasmgc` refuses a vector of an array of `f32`.** WebAssembly has no load of a vector from an array of the garbage collector's, so it could only go lane by lane. The hybrid module also refuses a store of `[i16; 4]` into a host slice. The spike ran the parsers in the retired pure mode, copying the bytes into GC arrays.
- **`mir2rs` refused no operation on `f32` or `Simd`, and no table of `f32`.** It refuses to export a function that takes `&[f32; 1024]`. So ours take slices, and compare their lengths once a call. It also refused a type that a private module has and another one exports.
- **A caller owns all memory**: the overlap, the output, planar or interleaved, and one scratch that all channels share. `swole` counts no allocation in a call. That was as easy as in Rust: `&mut` of several slices and a struct needs nothing in the proof but that lengths stay.

## What the proofs cost

Without tables and cases, the parsers have 600 lines, [31 of proof](proofs) and 17 of specs. The filterbanks have 886, and [134 of proof](../aac_dsp_spike/proofs). All of that is a bound for each loop: Rattle's `auto` did the rest. Floats cost nothing there, as nothing is claimed of their values. A trial of a crate takes 2 to 4 seconds, its proof 5 to 9, and `just mir` with the interpreter and all else 23, on that shared desktop. To claim how exact a transform is would take a theory of `f32` rounding errors, which we didn't try.

## Whether to go on

**We recommend a go for `kodecs-aac` in Rattle, through `mir2rs` in browsers too.** The maintainer decides, in [kodecs#556](https://github.com/moq-dev/kodecs/issues/556). The proof is cheap where a decoder is most exposed, in the parser. The filterbanks are exact enough and fast enough: stereo HE-AAC needs about 26 µs of them for 43 ms of sound with `simd128`. Under these conditions:

- WebAssembly from `mir2rs` ships, and that of `mir2wasmgc` doesn't.
- What makes the sound right is tested against `f64` and the vectors of ISO/IEC 14496-26, as no proof covers it. The README of that crate has to say so.
- What the spike left out is measured as it is written, first SBR's envelopes and high bands and parametric stereo's filters: they are the largest part, and nothing here says what they cost.
