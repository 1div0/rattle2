# Straight to WebAssembly GC

<!-- proven: collections -->
| Claim | How we know |
|---|---|
| [`mir2wasmgc`](#straight-to-webassembly-gc), behind `snek js`, translates MIR to WebAssembly that has the engine collect its garbage | **Tested**, [in detail](#straight-to-webassembly-gc), against Rattle's interpreter and `mir2rs` |
| [`collections`](../rattle/collections), scripts on `BTreeMap` and `Arc`, never panics | **Proven** by Rattle, about its MIR |
<!-- /proven -->

[`snek js`](../snek/src/js.rs) compiles one or more proven crates into one package. [`mir2wasmgc`](../mir2wasmgc/src/lib.rs) joins their MIR and interfaces before inferring pointer types. That gives the app a single standard library, one linear memory and one GC heap. A `Vec<String>` returned by one crate can move into another without copying its contents. Separate instances reject each other's handles.

```sh
just fetch moq_auth moq_route
just js moq_auth moq_route --out .tmp/web
```

Deploy or roll back the whole directory so `index.wasm`, `index.json`, `index.mjs`, `index.d.ts` and `index.d.mts` come from one trusted build. Import `instantiate` from [`index.mjs`](../mir2wasmgc/web.mjs) and pass it the bytes of `index.wasm` and the **text** of `index.json`. TypeScript's NodeNext resolver uses `index.d.mts` for that import. The JSON describes each export by full MIR path, its parameters and result by type number, and the fields and variants of each type. The moved `slab_store` functions retain their historical `slab::store` facade paths. The raw Wasm exports include unchecked constructors for its own use.

- `call(path, ...args)` takes numbers, bigints for 64 and 128 bits, booleans, `null` for unit, and handles. `make(type, tag, ...fields)` takes fields in declaration order, with an empty tag for a struct. `split(handle)` consumes a value and gives its tag and fields. Only the crate can construct a type with private fields or an invariant.
- An argument by value consumes the handle. `duplicate` makes another only for a `Copy` type. Conflicting uses of an object or byte range in one call throw before entering the crate. Using the owner again in a way that ends a loan invalidates the borrowed result. A trap retires the instance.
- `region(offset, length)` gives a byte range in host memory. Get its `.bytes` again after growing that memory. Pass the region to lend bytes or text. The binding checks UTF-8 for text. Static data and returned slices stay on the GC heap. `copyIn(type, items)` and `copyOut(handle)` convert lists, including UTF-8 bytes for strings. `copyInto(handle, bytes)` writes a returned mutable byte slice.

The [shared generator](../snek-ffi/src/typescript.rs) writes the declarations and the dispatch table in `index.json` from the same tree. Calls such as `api.moq_auth.Claims.validate` share a namespace with helpers such as `Claims.make` and `Claims.split`. Generic types, tuples and lists live under `api.types`. Use the declarations of the selected package for their names, since two layouts can have the same source name. The [compiled consumer](../mir2wasmgc/tests/consumer.mts) shows how to construct a list of owned strings, split a tagged result and dispose of a handle. `String.make` encodes text to UTF-8 and `String.split` decodes it. Both copy.

`reserve(length)` gives a persistent region. `copy(bytes)` gives a temporary one that expires at `end()`. Discard any views of temporary bytes before calling `end()`. Accessing the expired region throws, but an earlier `Uint8Array` view can still write to reused storage.

**Why it won:** beside `mir2js`, MoQ's two cores take half of the bytes or less and a tenth of the time or less, also in Bun, whose JavaScriptCore is Safari's. [Through streams and WebCodecs](#through-streams-and-webcodecs) in Chromium it receives frames as fast as `mir2js` to within 3%, and is faster on every other loop, if no payload is copied only to lend it. What `mir2js` was ahead at is a call that does next to nothing: reading one varint out of a `Uint8Array` costs 75 to 112 ns, and took 41 to 51 in TypeScript, as the bytes are copied first.

| | How we know |
|---|---|
| The MIR does what its contracts say | **Proven** by Rattle |
| Each [package](../mir2wasmgc/src/package.rs) gives the interpreter's recorded answers after `wasm-opt -O3` (Binaryen 133, pinned by `flake.lock`) | **Tested** in Node, Bun and headless Chromium, [separately and together](../mir2wasmgc/tests/web.rs). `moq_wire`, `moq_auth`, `moq_route`, `moq_mux_core`, `slab`, `moq_track` and `qmux` have single calls and scripts. `moq_json` and `moq_msf` have scripts only, so individual exports lack direct coverage there |
| The [binding](../mir2wasmgc/web.mjs) checks borrows, moves, and UTF-8 | **Tested** in the same engines, including [refusals and cross-crate calls](../mir2wasmgc/tests/web.mjs). Rattle's proof ends at MIR. The translator, glue, optimizer and engines are only tested |
| Hybrid and pure modules with and without redundant destructors agree with the interpreter | **Tested** on the [recordings](../mir2wasmgc/tests/crates.rs) of `varint`, `comb`, `collections`, `moq_auth`, `moq_wire` and `moq_mux_core`. Random [operator and memory tests](../mir2wasmgc/tests/programs.rs) compare with `mir2rs` |
| It refuses what it can't translate | **Tested**, [each construct by its name](../mir2wasmgc/tests/refuse.rs) |
| `mirtext` and the engine | Trusted |

**Trust boundary for this web report.** Rattle proves only the pinned MIR contracts. The translator, WasmGC backend, generated wrapper, runtime, Node, Bun, Chromium, `moq/js` differential runner, whole-script traces and benchmark timings are tested. They are not part of Rattle's proof.

- **`moq_mux_core` showed a mistake** that the other crates didn't: a struct whose one field is an enum without fields always got the first variant. It is fixed, and [a test](../mir2wasmgc/tests/run/memory.mir) has it. Signed 128-bit arithmetic now covers all four time and edit exports.
- **Two memories:** all that a program allocates is the garbage collector's, so there is no allocator to ship and nothing to free by hand. Only a slice of numbers that a host lends for a call is in a linear memory, where [`Lender`](../mir2wasmgc/glue.mjs) copies it, or where a host has reserved room and wrote it in place. A `pure` module takes an array of the garbage collector's there, and has no linear memory.
- **A slice is on one of the two.** A function that has one from the host and one of its own in the same place, as `moq_wire` does with `ietf`'s, gets a copy of the host's, and copies a `&mut` one back.
- **Lengths:** Rattle proves an index less than a length of 64 bits, and WebAssembly's arrays count in 32. So a longer allocation than 2^31 - 1 fails, as Rattle lets one, and a longer slice from a host traps.
- **A NaN loses the bits that say which it is,** once a program looks at them.
- **It refuses** `HashMap`, whose table has two types in one block, `Wait` and `Wake`, addresses as numbers, comparisons and fills of anything but bytes, `dyn`, pointers to functions, thread locals, some operations on `i128` and `u128`, a float's remainder, `mul_add`, and vectors of any size but 16 to 64 bytes.

## Sizes and times

`just js moq_wire moq_auth moq_route moq_mux_core slab moq_track qmux moq_json moq_msf` builds the [nine-crate test](../mir2wasmgc/tests/web.rs) with all exports. The Wasm is 3,278,111 bytes, or 1,311,410 bytes with `gzip -9n`. With `index.json` and `index.mjs`, the three runtime files total 1,347,876 bytes compressed separately. The two identical declaration files add 30,053 bytes each. The table uses the same compression for the Wasm of each crate built separately.

| crate | gzipped Wasm bytes |
|---|---:|
| `moq_wire` | 280,564 |
| `moq_auth` | 54,854 |
| `moq_route` | 631,432 |
| `moq_mux_core` | 31,704 |
| `slab` | 16,736 |
| `moq_track` | 159,869 |
| `qmux` | 166,687 |
| `moq_json` | 15,788 |
| `moq_msf` | 33,041 |

`just gc-bench` checks the recorded cases against Rattle's interpreter before timing every fifth case of each function. Both timing tables use the fastest of seven samples for each operation. Each cell in the first table sums the function times in milliseconds for one run on ARM64 Linux with Binaryen 133. The order is Node (V8), Bun (JavaScriptCore), Chromium (V8).

| crate | WasmGC V1 `-O3` | `snek rs` wasm32 `-O3` | Ready to replace `moq/js`? |
|---|---:|---:|---|
| `moq_wire` | 3.800 / 3.892 / 3.482 | 0.914 / 0.841 / 0.805 | No. Only four lite message kinds have direct comparisons. |
| `moq_auth` | 1.327 / 1.470 / 1.168 | 0.694 / 0.638 / 0.628 | No. The caller-facing replacement review remains open. |
| `moq_route` | 80.129 / 80.854 / 68.258 | 11.123 / 10.605 / 10.579 | No. Route scripts use the Rust network model as their reference. |
| `moq_mux_core` | 0.062 / 0.070 / 0.055 | 0.027 / 0.027 / 0.025 | No. Direct timings cover fragment decoding only. |
| `slab` | 0.177 / 0.172 / 0.165 | 0.067 / 0.069 / 0.064 | No. There is no comparable public slab operation in `moq/js`. |
| `moq_track` | 156.021 / 89.911 / 111.003 | 9.832 / 9.530 / 9.944 | No. Track traces use the Rust network model as their reference. |
| `qmux` | 2.371 / 2.818 / 2.005 | 0.622 / 0.851 / 0.588 | No. The direct comparison covers scalar varints only. |
| `moq_json` | 0.041 / 0.042 / 0.036 | 0.011 / 0.012 / 0.010 | No. The separate `parity/json` application test lacks a WasmGC bridge. |
| `moq_msf` | 0.094 / 0.105 / 0.083 | 0.044 / 0.043 / 0.041 | No. The separate `parity/msf` application test lacks a WasmGC bridge. |

`just ffi-js` compares the generated package with [the pinned `moq/js` sources](https://github.com/moq-dev/moq/tree/e54eebe875009541acfb8c8ca45a0dfe40c4c987/js) in all three engines. It checks 6,248 auth and mux inputs against the documented agreement and difference rules, 21,852 wire reads (132 outside the JS numeric range), 427 wire writes (another 133 excluded for width) and 515 QMux integers. It also compares 19,097,102 bytes of intermediate state and replies across 1,292 recorded and seeded-random route and track scripts. The recorded traces must also match the interpreter's hashes.

These paired measurements use the same accepted inputs on both sides, in nanoseconds per call, again in Node / Bun / Chromium order. They include wrapper work such as encoding the path, copying the fragment input and building the datagram. The five other cores lack a direct pairing in this harness.

| operation | WasmGC package | `moq/js` |
|---|---:|---:|
| Auth path validation | 69,236.3 / 1,398.1 / 64,854.4 | 526.9 / 213.0 / 1,036.0 |
| Mux fragment decoding | 82,135.9 / 7,802.9 / 68,786.4 | 2,652.0 / 3,910.7 / 2,864.1 |
| Lite07 datagram encoding | 130,821.4 / 188,000.7 / 108,942.3 | 1,101.1 / 607.4 / 1,457.1 |
| QMux varint construction and access | 1,370.2 / 1,010.6 / 1,014.6 | 14.4 / 14.8 / 13.1 |

Rattle proves contracts on its MIR only. The WasmGC backend, optimizer, wrappers, runtime, parity checks, JS and Wasm engines and benchmark-only dispatch changes are tested. This ARM64 run used fetched MIR and ran no prover.

At `gc V1 -O3`, the recorded `moq_wire` exports take 251,013 gzipped bytes and all exports take 278,342, each including 415 bytes of benchmark glue. The following package sizes count the Wasm alone and the sum of the three separately compressed runtime files, including Wasm, before application bundling.

| `moq_wire` package | gzipped Wasm bytes | gzipped runtime bytes |
|---|---:|---:|
| Read | 53,311 | 62,727 |
| Read and write | 71,464 | 81,055 |
| Seven kinds, read | 32,085 | 41,501 |
| Seven kinds, read and write | 43,876 | 53,467 |

The benchmark restricts message dispatch to Setup, Announce, Subscribe, Group, Datagram, Tracks and Goaway. It exercises all seven kinds and checks that Probe traps. Production exports are unchanged. Even the restricted read/write Wasm exceeds 40 kB, so [#173](https://github.com/kixel-ai/rattle2/issues/173) stays open for [measurement after subtype-enum lowering](../quest/m14/wasmgc-subtype-enums.md) before deciding whether to split the entry points.

`just gc-bench` compares it with `mir2rs` and with the handwritten varints of [`moq/js`](https://github.com/moq-dev/moq/tree/main/js/net), and stops if any two answers differ. The tables here are what led to the pick, on an ARM server that others share. [This commit](https://github.com/kixel-ai/rattle2/commit/7fa5952876265cce643dd431fda313fd9f997c3e) measured them, and [this one](https://github.com/kixel-ai/rattle2/commit/86f5a355c811945b57133aef05fe9436be759d47) `moq_auth` and `moq_wire` again, while `mir2js` was still there to compare with. The gzipped bytes are with the JavaScript to load each, of the exports that all kinds have. Those of `mir2rs` have no JavaScript for its objects yet, and those need a `free`.

| | `mir2js` | `mir2rs`, `-Oz` / `-O3` | V0 | V1 | V0, `-Oz` / `-O3` | V1, `-Oz` / `-O3` | pure V1, `-O3` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `varint` | 5,208 | 13,691 / 13,553 | 2,091 | 2,091 | 1,416 / 1,357 | 1,416 / 1,357 | 1,437 |
| `comb` | 2,641 | 14,009 / 13,646 | 1,768 | 1,768 | 1,597 / 1,600 | 1,597 / 1,600 | 1,659 |
| `moq_auth` | 106,740 | 45,710 / 55,762 | 92,802 | 87,717 | 58,437 / 54,531 | 55,364 / 51,658 | 48,715 |
| `moq_wire` | 539,912 | 156,986 / 222,760 | 420,103 | 399,243 | 267,695 / 260,601 | 257,296 / 251,013 | 240,959 |
| `moq_wire`, all exports | 601,687 | | 443,478 | 421,908 | 292,542 / 285,324 | 281,528 / 274,813 | 263,411 |

V0 is as translated. V1 leaves out each destructor that only frees memory, a rule that no proof covers. V2 is either after `wasm-opt`.

| Node / Bun / Chromium | `mir2js` | `mir2rs`, `-O3` | V0 | V1, `-O3` | pure V1, `-O3` |
|---|---:|---:|---:|---:|---:|
| `moq_auth`, its cases, ms | 26 / 37 / 21 | 0.7 / 0.6 / 0.6 | 2.0 / 1.8 / 1.7 | 1.4 / 1.4 / 1.2 | 1.8 / 2.5 / 1.4 |
| `moq_wire`, its cases, ms | 94 / 129 / 81 | 0.9 / 0.9 / 0.8 | 5.9 / 5.9 / 5.0 | 4.0 / 3.9 / 3.5 | 4.5 / 5.6 / 4.0 |
| `comb`, 960 samples, µs | 9.1 / 10.7 / 9.0 | 2.2 / 2.6 / 2.2 | 2.1 / 2.9 / 2.1 | 2.1 / 2.7 / 2.1 | 2.2 / 2.9 / 2.1 |
| `varint::value`, bytes in place, ns | 51 / 51 / 41 | 25 / 64 / 29 | 26 / 65 / 30 | 25 / 64 / 29 | 41 / 85 / 30 |
| and from a `Uint8Array`, ns | 50 / 50 / 41 | 80 / 79 / 76 | 82 / 113 / 78 | 79 / 112 / 75 | 282 / 882 / 111 |
| `BTreeMap<u64, u64>`, ns for a key | 1,376 / 2,126 / 1,383 | | 108 / 106 / 110 | 83 / 72 / 78 | 83 / 71 / 78 |

Bytes from a `Uint8Array` into a module, in ns:

| Node / Bun / Chromium | 10 B | 200 B | 3.8 kB | 64 kB |
|---|---:|---:|---:|---:|
| Hybrid, one `set` | 56 / 45 / 44 | 61 / 51 / 52 | 94 / 84 / 88 | 752 / 705 / 717 |
| Pure, through a linear memory | 70 / 58 / 58 | 192 / 208 / 164 | 2,434 / 2,579 / 2,106 | 41,645 / 45,832 / 35,122 |
| Pure, a call for each byte | 226 / 811 / 84 | 4,759 / 15,994 / 1,892 | 89,891 / 285,912 / 35,122 | 1.5 / 5.3 / 0.6 ms |

- **The linear memory earns its place.** JavaScript has no way to copy a whole array into the garbage collector's, so pure modules pay up to 65 times as much for the copy.
- **JavaScriptCore doesn't fall behind V8** where the garbage collector is used. An `array.copy` of 64 kB takes 0.71 µs there and 1.3 in V8, a read behind a `ref.cast` 1.5 and 1.3 times one without, and maps the same in both.
- **What was planned and isn't built, so these numbers aren't of it:**
  - An enum was to be a WebAssembly struct with a subtype for each variant, and `Option<Box<T>>` a reference that may be null. Here each is a tag and slots that the variants share, in locals wherever MIR has the value in one, and in the slots of whatever struct holds it. That allocates nothing for an enum, but a large one, such as `moq_wire`'s messages, is many slots to copy. We didn't measure the other way.
  - A payload was to stay a `Uint8Array` that the module only refers to, by an `externref`. MIR has no type for one, and none of [the loops below](#through-streams-and-webcodecs) needs one, as no module there holds a payload between two calls. A host that keeps a payload in JavaScript lends just its header. That is [as fast on video](#through-streams-and-webcodecs) as having the payload in the module's memory, and a bit slower on audio.
- **`mir2rs` is still smaller for `moq_wire`, by 38%, and four times as fast.** Its shortcomings on the web are the allocator that each package brings, a `free` for each object, and `rustc` in between, which [this repository's plan](../quest/m14/README.md) for the web rejected.

## Through streams and WebCodecs

A web page gets a payload from the browser and gives it back, which JavaScript does without a copy of its own. `just gc-bench web` times that, now beside `moq/js`'s varints. The tables here are beside `mir2js`, as [measured for the pick](https://github.com/kixel-ai/rattle2/commit/df24fcbe240c1cf63e052090c8328353343dd08d), in [handwritten loops](../mir2wasmgc/bench/web.mjs) that differ only in who has the bytes:

- **Whole:** lend the module all bytes, which `Lender` copies.
- **Header:** lend it only the header. The payload stays in JavaScript.
- **In place:** the bytes are in room that the host [reserved](../mir2wasmgc/glue.mjs) in the module's memory. To publish, `copyTo` writes there, and a `WritableStream` gets a view of it.

To receive frames, each stream's chunk is copied once to a buffer that is used again, and an `EncodedVideoChunk` is made right from there. That buffer was JavaScript's for `mir2js`, as it is for header, and the module's for in place. Whole makes a new buffer for a payload that two chunks have parts of.

**All of this is only tested and measured.** Rattle proves the MIR of the crates, and nothing of the translator, the glue, the engine or the web's APIs. What the loops call are [a few functions](../mir2wasmgc/bench/frames.mir) of handwritten MIR around the crates' own, and nothing proves those. The benchmark stops if any variant gives other bytes than it should.

Chromium, µs for a frame, as the median of three runs. The range is beside the quickest way that any loop had with `mir2js` in the same run:

| | No codec | `mir2js` | Whole | Header | In place | In place beside `mir2js`, and its range | p99, `mir2js` / in place | Heap for a frame, kB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Receive audio, 200 B | 0.88 | 0.96 | 0.98 | 1.05 | 0.94 | 0.98 (0.98 to 1.00) | 10.9 / 3.32 | 0.3 / 0.2 |
| Receive a P-frame, 8 kB | 8.07 | 8.11 | 9.30 | 8.40 | 8.11 | 1.03 (1.02 to 1.05) | 58.7 / 45.9 | 0.5 / 0.4 |
| Receive a P-frame, 64 kB | 50.0 | 50.3 | 70.3 | 50.0 | 50.7 | 1.01 (1.01 to 1.01) | 908 / 751 | 1.7 / 1.5 |
| Receive a keyframe, 256 kB | 203 | 201 | 286 | 203 | 206 | 1.02 (1.01 to 1.02) | 1,938 / 2,203 | 5.7 / 5.5 |
| Publish audio, 200 B | 2.32 | 3.13 | 3.50 | 2.56 | 2.46 | 0.78 (0.78 to 0.79) | 35.1 / 4.71 | 4.5 / 0.8 |
| Publish a P-frame, 8 kB | 2.75 | 3.57 | 17.8 | 3.03 | 2.91 | 0.81 (0.81 to 0.82) | 32.8 / 10.5 | 2.0 / 0.8 |
| Publish a P-frame, 64 kB | 6.33 | 7.33 | 113 | 6.67 | 6.67 | 0.91 (0.87 to 0.91) | 63.3 / 29.0 | 2.1 / 0.9 |
| Publish a keyframe, 256 kB | 23.1 | 24.4 | 461 | 23.1 | 23.1 | 0.97 (0.93 to 0.97) | 154 / 95.6 | 2.2 / 1.1 |
| Receive a datagram, 1.2 kB | 3.40 | 4.26 | 3.67 | 3.67 | 3.40 | 0.80 (0.79 to 0.80) | 9.96 / 7.23 | 3.3 / 0.7 |
| Publish a datagram, 1.2 kB | 2.38 | 3.24 | 5.16 | 2.66 | 2.58 | 0.78 (0.76 to 0.80) | 7.34 / 4.57 | 2.8 / 0.9 |
| Control, 16 B, alone | 3.42 | 10.2 | 4.43 |  | 4.38 | 0.43 (0.42 to 0.43) | 37.6 / 18.6 | 33.1 / 3.0 |
| Control, 16 B, 8 in a chunk | 0.57 | 6.41 | 1.29 |  | 1.21 | 0.19 (0.19 to 0.19) | 12.7 / 6.62 | 13.5 / 2.3 |
| Control, 64 B, alone | 3.34 | 7.21 | 3.96 |  | 3.87 | 0.54 (0.53 to 0.55) | 39.3 / 33.7 | 8.2 / 1.7 |
| Control, 64 B, 8 in a chunk | 0.57 | 3.24 | 0.98 |  | 0.88 | 0.27 (0.27 to 0.27) | 14.7 / 7.27 | 4.5 / 1.0 |
| Scan 8 kB |  | 95.0 | 22.5 |  | 22.5 | 0.24 (0.24 to 0.24) | 162 / 27.5 | 433 / 34.1 |
| Scan 64 kB |  | 745 | 183 |  | 183 | 0.24 (0.24 to 0.24) | 808 / 225 | 3,446 / 271 |
| Scan 256 kB |  | 3,025 | 730 |  | 727 | 0.24 (0.24 to 0.24) | 3,067 / 780 | 13,781 / 1,082 |

Node and Bun have no WebCodecs, so a `slice` stands in for making a chunk, and a `set` for `copyTo`. `mir2js` / in place, µs, and one beside the other:

| | Node | | Bun | |
|---|---:|---:|---:|---:|
| Receive audio, 200 B | 0.67 / 0.68 | 1.02 (1.02 to 1.04) | 0.17 / 0.29 | 1.74 (1.72 to 1.75) |
| Receive a P-frame, 8 kB | 2.15 / 2.19 | 1.03 (1.02 to 1.03) | 1.33 / 1.46 | 1.12 (1.10 to 1.12) |
| Receive a P-frame, 64 kB | 10.7 / 10.9 | 1.04 (1.02 to 1.06) | 7.52 / 7.86 | 1.04 (1.03 to 1.08) |
| Receive a keyframe, 256 kB | 40.5 / 41.7 | 1.03 (1.03 to 1.05) | 28.0 / 29.5 | 1.03 (1.02 to 1.05) |
| Publish audio, 200 B | 1.34 / 0.45 | 0.33 (0.33 to 0.34) | 1.67 / 0.47 | 0.28 (0.28 to 0.29) |
| Publish a P-frame, 8 kB | 1.94 / 0.82 | 0.42 (0.42 to 0.42) | 1.92 / 0.78 | 0.40 (0.39 to 0.41) |
| Publish a P-frame, 64 kB | 4.41 / 3.04 | 0.69 (0.69 to 0.69) | 4.81 / 3.24 | 0.67 (0.67 to 0.68) |
| Publish a keyframe, 256 kB | 12.3 / 10.4 | 0.88 (0.85 to 0.88) | 12.7 / 10.1 | 0.82 (0.80 to 0.84) |
| Receive a datagram, 1.2 kB | 1.85 / 1.59 | 0.86 (0.71 to 0.90) | 1.55 / 1.13 | 0.73 (0.72 to 0.73) |
| Publish a datagram, 1.2 kB | 1.31 / 0.51 | 0.39 (0.38 to 0.40) | 1.47 / 0.56 | 0.37 (0.37 to 0.38) |
| Control, 16 B, alone | 10.1 / 1.47 | 0.14 (0.14 to 0.15) | 13.9 / 1.67 | 0.12 (0.12 to 0.12) |
| Control, 16 B, 8 in a chunk | 9.21 / 0.94 | 0.10 (0.10 to 0.10) | 11.7 / 1.04 | 0.09 (0.09 to 0.09) |
| Control, 64 B, alone | 4.41 / 0.94 | 0.21 (0.20 to 0.22) | 5.28 / 1.21 | 0.23 (0.23 to 0.24) |
| Control, 64 B, 8 in a chunk | 3.52 / 0.52 | 0.15 (0.14 to 0.15) | 4.14 / 0.62 | 0.15 (0.15 to 0.15) |
| Scan 8 kB | 114 / 28.1 | 0.25 (0.24 to 0.25) | 75.1 / 30.4 | 0.41 (0.39 to 0.43) |
| Scan 64 kB | 907 / 222 | 0.24 (0.24 to 0.25) | 583 / 244 | 0.41 (0.40 to 0.44) |
| Scan 256 kB | 3,699 / 889 | 0.24 (0.24 to 0.24) | 2,414 / 968 | 0.40 (0.38 to 0.43) |

- **Receiving is a tie, and all else is faster.** In place takes 0.98 to 1.03 of `mir2js`'s time to receive frames, and 0.78 to 0.97 to publish them. The most it loses is 4 µs of the 201 for a keyframe of 256 kB.
- **Beside handwritten JavaScript it is a bit behind.** With the varints of `moq/js` in the quickest of these loops, on a shared desktop at a load of 26 to 48 on 32 threads, in place takes 1.00 to 1.11 of the time in Chromium, 1.05 to 1.42 in Node, and 1.08 to 1.99 in Bun, where audio is worst, at about 0.1 µs a frame.
- **In place and header are about as fast.** On audio and datagrams in place is 4 to 10% quicker, as nothing is lent. On video neither is, so a binding may leave payloads in JavaScript if that is simpler.
- **A new buffer for each payload is what costs,** with either translator and with no codec at all: receiving 64 or 256 kB then takes 37 to 39% longer. Handing that buffer to the browser with `transfer` wins it back, and WebAssembly's memory can't be handed over. Reading into one buffer (BYOB) wins back about half.
- **Bun is where receiving small frames is slower**, by 0.12 µs for audio and 0.13 for 8 kB. At 50 frames of audio a second that is 6 µs of each second. Header is slower yet there.
- **Lending a payload whole is what to avoid.** To publish 256 kB it takes 20 times as long, as the module copies the payload byte by byte into an array of the garbage collector's: it has a slice of its own in the same place, [as above](#straight-to-webassembly-gc).
- **The browser is most of a frame.** An `EncodedVideoChunk` copies its data, which takes 0.5 µs for 16 B, 4 for 8 kB, 20 for 64 kB and 80 for 256 kB, from either memory. A `set` into the module takes 12 ns, 0.1 µs, 0.7 and 3.0.
- **Small messages are where `mir2js` was slow:** 2 to 5 times. Its `messages::read` gave 390 values for one message, in 17 to 33 µs, and `mir2wasmgc`'s 34, in 0.2 to 0.6. A call that gives three numbers was faster in `mir2js`, at 36 to 49 ns in place of 65 to 153.
- **A scan needs every byte**, so no header helps. `moq_mux_core` finds Annex B units four times as fast in WebAssembly as in TypeScript, 2.5 times in Bun.
- **What these numbers aren't of:** the streams are the browser's own but local, with chunks of 37 B to 64 kB, so no QUIC and no WebTransport is in them. The chunks are never decoded. Others used the server, and a p99 has their noise. V8 says its heap's size to 0.1 MB, so small figures are rough. The modules are V1 after `wasm-opt -O3`.
