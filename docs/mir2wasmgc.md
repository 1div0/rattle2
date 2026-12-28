# Straight to WebAssembly GC

<!-- proven: collections -->
| Claim | How we know |
|---|---|
| [`mir2wasmgc`](#straight-to-webassembly-gc), behind `snek js`, translates MIR to WebAssembly that has the engine collect its garbage | **Tested**, [in detail](#straight-to-webassembly-gc), against Rattle's interpreter and `mir2rs` |
| [`collections`](../rattle/collections), scripts on `BTreeMap` and `Arc`, never panics | **Proven** by Rattle, about its MIR |
<!-- /proven -->

**`mir2llvm` for wasm32 [is to replace it](mir2llvm.md#for-the-web)**: it is smaller and faster on MoQ's cores, and refuses less. Until [that cutover](https://github.com/kixel-ai/rattle2/issues/568) `snek js` writes WasmGC, and it gets no new features.

[`snek js`](../snek/src/js.rs) compiles one or more proven crates into one package. [`mir2wasmgc`](../mir2wasmgc/src/lib.rs) joins their MIR and interfaces before inferring pointer types. That gives the app a single standard library, one linear memory and one GC heap. A `Vec<String>` returned by one crate can move into another without copying its contents. Separate instances reject each other's handles.

```sh
just fetch moq_auth moq_route
just js moq_auth moq_route --out .tmp/web
```

By default `snek js` omits the functions in `[rs].interpreted` and, when there is no `[js]`, the exports under `cases::`. Pass `--include-tests` to build the full replay package. Filtering happens before linking, so the harnesses bring no extra types or functions into production unless the remaining exports use them.

`just js FOLDER` builds the [library of several crates](snek-ffi.md#a-library-of-several-crates) in that folder, with only the exports that its `library.toml` picks.

Deploy or roll back the whole directory so `index.wasm`, `index.json`, `index.mjs`, `shared.mjs`, `index.d.ts` and `index.d.mts` come from one trusted build. `load()` of [`index.mjs`](../mir2wasmgc/web.mjs) gets the files beside it, as the [native packages](snek-ffi.md#node-and-react-native) of the same crates do. Or pass `instantiate` the bytes of `index.wasm` and the **text** of `index.json`. TypeScript's NodeNext resolver uses `index.d.mts` for that import. The JSON describes each export by full MIR path, its parameters and result by type number, and the fields and variants of each type. The moved `slab_store` functions retain their historical `slab::store` facade paths. The raw Wasm exports include unchecked constructors for its own use.

- `call(path, ...args)` takes numbers, bigints for 64 and 128 bits, booleans, `null` for unit, and handles. `make(type, tag, ...fields)` takes fields in declaration order, with an empty tag for a struct. `split(handle)` consumes a value and gives its tag and fields. Only the crate can construct a type with private fields or an invariant.
- An argument by value consumes the handle. `duplicate` makes another only for a `Copy` type. Conflicting uses of an object or byte range in one call throw before entering the crate. Using the owner again in a way that ends a loan invalidates the borrowed result. A trap retires the instance.
- `region(offset, length)` gives a byte range in host memory. Get its `.bytes` again after growing that memory. Any bulk byte conversion (`copyIn`, `copyOut`, `copyInto`, or `decode`) may grow linear memory and detach cached `.bytes` views, so reacquire them afterward. Pass the region to lend bytes or text. The binding checks UTF-8 for text. Static data and returned slices stay on the GC heap. `copyIn(type, items)` and `copyOut(handle)` convert lists, including UTF-8 bytes for strings. `copyInto(handle, bytes)` writes a returned mutable byte slice.

The [shared generator](../snek-ts/src/lib.rs), re-exported as `snek_ffi::typescript` for native bindings, writes the declarations and the dispatch table in `index.json` from the same tree. Calls such as `api.moq_auth.Claims.validate` share a namespace with helpers such as `Claims.make` and `Claims.split`. Generic types, tuples and lists live under `api.types`. Use the declarations of the selected package for their names, since two layouts can have the same source name. `split` has no declaration for a type whose fields are private. Byte-list `split`, `Vec_u8.bytes` and `copyBytes` give a list of bytes as an independent `Uint8Array`. The [compiled consumer](../mir2wasmgc/tests/consumer.mts) shows how to construct a list of owned strings, split a tagged result and dispose of a handle. `String.make` encodes text to UTF-8 and `String.split` decodes it. Both copy.

`reserve(length)` gives a persistent region. `copy(bytes)` gives a temporary one that expires at `end()`. Discard any views of temporary bytes before calling `end()`. Accessing the expired region throws, but an earlier `Uint8Array` view can still write to reused storage.

## Host copies

`just js qmux --copy-report --fail-on-copy` prints `[]` on stdout and builds the package. `--copy-report` lists each host slice that the generated export shell copies from linear memory into a GC array. For example, `just js moq_wire --copy-report` prints

```json
[{"export":"moq_wire::drafts::read_draft","parameter":3,"ty":"&[u8]","copy_back":false}]
```

Parameters count from zero, including the receiver. `copy_back` means a mutable slice also gets copied back after the call. `--fail-on-copy` rejects any entry before writing files. For packages with intentional copies, check the JSON against the exact export and parameter pairs the app allows. Neither flag counts explicit JS conversions or copies made by the crate itself, such as keeping an owned message payload.

The [production test](../mir2wasmgc/tests/web.rs) checks both the report and the underlying slice memories for `qmux::edge::impl-Endpoint::handle_record` and `moq_wire::messages::read`. Both read the loan directly. A decoder that replaces consumed input with `&[]` needs no backing storage for the empty slice. Grouping the input as fixed-width arrays still addresses the same numbers. Neither operation forces the input onto the GC heap. This lowering is **tested** against Rattle's interpreter. Only the original 64-bit MIR is **proven**.

### Reuse a region across frames

`RegionPool` reserves a fixed number of equal-sized slots up front (one by default). Acquire a slot for each outstanding frame. Exhaustion throws, so bound concurrency to the slot count. The same slot reuses its view until memory grows. Read `.bytes` again after any operation that may grow memory, including across an `await`. While a stream owns a view, avoid growing memory and wait for the write to finish before releasing the slot. A released slot and any views of it belong to the next caller.

```js
import { load, RegionPool } from "./index.mjs";

const api = await load();
const pool = new RegionPool(api, frameCapacity, maxInFlight);

async function publish(chunk, writer) {
    const slot = pool.acquire();
    try {
        chunk.copyTo(slot.bytes);
        await writer.write(slot.bytes.subarray(0, chunk.byteLength));
    } finally {
        pool.release(slot);
    }
}
```

For fixed-size frames pass `slot.bytes` directly to avoid even the prefix view. On receive, write the stream bytes into the slot and give `new EncodedVideoChunk` only the filled prefix. Passing a region to a Wasm export lends its entire length, including any unused tail.

**Why it won:** beside `mir2js`, MoQ's two cores take half of the bytes or less and a tenth of the time or less, also in Bun, whose JavaScriptCore is Safari's. [Through streams and WebCodecs](#through-streams-and-webcodecs) in Chromium it receives frames as fast as `mir2js` to within 3%, and is faster on every other loop, if no payload is copied only to lend it. What `mir2js` was ahead at is a call that does next to nothing: reading one varint out of a `Uint8Array` costs 75 to 112 ns, and took 41 to 51 in TypeScript, as the bytes are copied first.

| | How we know |
|---|---|
| The 64-bit MIR does what its contracts say | **Proven** by Rattle |
| Each [package](../mir2wasmgc/src/package.rs) gives the interpreter's recorded answers after `wasm-opt -O3` (Binaryen 133, pinned by `flake.lock`) | **Tested** in Node, Bun and headless Chromium, [separately and together](../mir2wasmgc/tests/web.rs). `moq_wire`, `moq_auth`, `moq_route`, `moq_mux_core`, `slab`, `moq_track` and `qmux` have single calls and scripts. `moq_json` and `moq_msf` additionally pair caller fixtures and replay 96 and 140 application-case exports in the web harness |
| The [binding](../mir2wasmgc/web.mjs) checks borrows, moves, and UTF-8 | **Tested** in the same engines, including [refusals and cross-crate calls](../mir2wasmgc/tests/web.mjs). Rattle's proof ends at MIR. The translator, glue, optimizer and engines are only tested |
| Optimized modules agree with the interpreter | **Tested** on the [recordings](../mir2wasmgc/tests/crates.rs) of `varint`, `comb`, `collections`, `moq_auth`, `moq_wire` and `moq_mux_core`. The [destructor test](../mir2wasmgc/tests/drops.rs) replays `owners` and `swapped` with and without drop elision. Random [operator and memory tests](../mir2wasmgc/tests/programs.rs) compare with `mir2rs` |
| It refuses what it can't translate | **Tested**, [each construct by its name](../mir2wasmgc/tests/refuse.rs) |
| `mirtext` and the engine | Trusted |

- **MIR pointers have no type.** The [pointer analysis](../mir2wasmgc/src/vars.rs) infers the type from loads and stores. It rejects a pointer if its uses require incompatible types.
- **Each WasmGC array has one element type.** A `BTreeMap` node therefore stores keys and values in separate arrays. The translator [replaces twelve MIR functions](../mir2wasmgc/src/instead.mir) to handle typed storage. Tests check these replacements. Rattle's proof covers the original functions.
- **`moq_mux_core` showed a mistake** that the other crates didn't: a struct whose one field is an enum without fields always got the first variant. It is fixed, and [a test](../mir2wasmgc/tests/run/memory.mir) has it. Signed 128-bit arithmetic now covers all four time and edit exports.
- **Every module uses two memories.** The garbage collector owns everything the program allocates, so there is no allocator to ship and nothing to free by hand. A host lends a slice of numbers for a call through linear memory. [`Lender`](../mir2wasmgc/glue.mjs) copies it there, or the host reserves room and writes it in place.
- **A slice is on one of the two.** If a function needs the same pointer to address both a host slice and GC data, the shell copies the host slice and copies a mutable one back. See [host copies](#host-copies).
- **Lengths:** Rattle proves an index less than a length of 64 bits, and WebAssembly's arrays count in 32. So a longer allocation than 2^31 - 1 fails, as Rattle lets one, and a longer slice from a host traps.
- **A NaN loses the bits that say which it is,** once a program looks at them.
- **It refuses** `HashMap`, whose table has two types in one block, `Wait` and `Wake`, addresses as numbers, comparisons and fills of anything but bytes, `dyn`, pointers to functions, thread locals, some operations on `i128` and `u128`, a float's remainder, `mul_add`, and vectors of any size but 16 to 64 bytes.

## Sizes and times

On x86-64 Linux with Binaryen 133, `just js moq_wire` produced 129,635 bytes of Wasm compressed with `gzip -9n` (10 exports), versus 290,039 bytes with `--include-tests` (43 exports).

The following earlier measurements include the harnesses. To build the [nine-crate test](../mir2wasmgc/tests/web.rs) with all exports, use `just js --include-tests moq_wire moq_auth moq_route moq_mux_core slab moq_track qmux moq_json moq_msf`. The Wasm was 3,278,111 bytes, or 1,311,410 bytes with `gzip -9n`. With `index.json` and `index.mjs`, the three runtime files total 1,347,876 bytes compressed separately. The two identical declaration files add 30,053 bytes each. The table uses the same compression for the Wasm of each crate built separately.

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

`just gc-bench` checks the recorded cases against Rattle's interpreter before timing every fifth case of each function. Its table uses the fastest of seven samples for each operation. The paired table below reports the median and range of seven samples from the latest x86-64 Linux run. Each cell in the first table sums the function times in milliseconds for one run on ARM64 Linux with Binaryen 133. The order is Node (V8), Bun (JavaScriptCore), Chromium (V8).

| crate | WasmGC V1 `-O3` | `snek rs` wasm32 `-O3` | Ready to replace `moq/js`? |
|---|---:|---:|---|
| `moq_wire` | 3.800 / 3.892 / 3.482 | 0.914 / 0.841 / 0.805 | No. Its codec entry points cover 55 message kinds, while caller-facing read/write vectors cover four Lite kinds. Endpoint-only and wide-number exclusions are recorded. |
| `moq_auth` | 1.327 / 1.470 / 1.168 | 0.694 / 0.638 / 0.628 | No. Grant validation checks expiry, JS checks list limits earlier and accepts legacy patterns. Flat grants cannot express bitrate caps or hidden exclusions. JS also owns the wire schemas and signing. |
| `moq_route` | 80.129 / 80.854 / 68.258 | 11.123 / 10.605 / 10.579 | No. Prefix sets cover changed paths and grants. JS has no equivalent of the whole relay router. |
| `moq_mux_core` | 0.062 / 0.070 / 0.055 | 0.027 / 0.027 / 0.025 | No. Timestamp range, rounding and fragment refusals differ. JS lacks the Annex B and AV1 unit parsers. |
| `slab` | 0.177 / 0.172 / 0.165 | 0.067 / 0.069 / 0.064 | No. There is no comparable public slab operation in `moq/js`; its web exports are covered by the web package tests. |
| `moq_track` | 156.021 / 89.911 / 111.003 | 9.832 / 9.530 / 9.944 | No. Subscription and datagram scripts agree. Late-group delivery differs, and the other five scripts depend on Rust cache and routing rules. |
| `qmux` | 2.371 / 2.818 / 2.005 | 0.622 / 0.851 / 0.588 | No. Varints agree. JS has no matching sans-I/O endpoint oracle. |
| `moq_json` | 0.041 / 0.042 / 0.036 | 0.011 / 0.012 / 0.010 | No. The core takes document blocks. The adapter builds them from JS values and walks results with `next_member` and `next_element`. |
| `moq_msf` | 0.094 / 0.105 / 0.083 | 0.044 / 0.043 / 0.041 | No. Init resolution and track selection have typed inputs. JS also parses catalog JSON, handles extensions and inspects codec initialization data. |

The [paired harness](../parity/js/compare.ts) runs the same bundle in Node, Bun and headless Chromium. `just ffi-js` uses the [auth](https://github.com/moq-dev/moq/tree/e54eebe875009541acfb8c8ca45a0dfe40c4c987/js), [network](https://github.com/moq-dev/moq/tree/1331ffec0200ceedb86f5d3b18cac7afc527f69e/js) and [application](https://github.com/moq-dev/moq/tree/b4a2b70402c241f63eccb6137e95ab20c5137caa/js) pins. Rattle proves the MIR contracts only. These comparisons and measurements test the web backend, runtime, adapters and engines.

- **Auth and mux** cover 6,821 vectors. All 394 combined scope checks agree, including 367 refusals. Another 179 checks compare expiry, not-before and cadence rounding to the JS adapter’s integer arithmetic. Of 74 upstream grants, the JS schema refuses 50, 19 convert through the wrapper and five need richer access fields. Lease scheduling has no JS counterpart.
- **Wire** compares four Lite kinds through `read` and `write`. Of 21,852 reads, 132 exceed JS widths. It compares 427 writes and excludes 133 more for width. [Codec entry points](../parity/js/wire.ts) cover 55 Lite and IETF kinds and 15 announcement streams. Of 404 codec cases, 382 are comparable, including 23 decode-only cases and 12 projected encodings. Another 20 are Rust-only and two exceed JS precision. QMux checks 515 integers.
- **Route and track** match the Rust model on 19,092,582 trace bytes across 1,298 scripts. On seven recorded route changes JS prefix operations agree on five results and two refusals. The JS track runner agrees on all 96 subscription and 96 datagram scripts after omitting the Rust cache byte count. Of 98 late scripts in receive mode, 83 match exactly, 11 differ on frames drained from dropped groups and four have [specific differences](../parity/js/cores.ts) in expiry, termination or write results. The runner exposes completion and expiry through the [same test hooks](../parity/js/track-hooks.ts) as `just track-js`.
- **JSON** compares frame choices, payload values and decoded results on the JS-number half of the generated scripts. It runs 500 snapshot scripts through the first oversized snapshot (139 reach one, after which JS resynchronizes differently), 461 window scripts and 39 stream scripts. The textual parser probes and wider Rust numbers remain in `just json-js`.
- **MSF** compares 448 init reads and writes, 19 typed refusals and 73 track lists. It projects the init fields from the application catalogs and recorded init cases. The list comparison uses unambiguous names and common containers without codec-specific setup or fractional sizes. `just msf-js` reports full-catalog differences. The web harness separately checks 96 JSON and 140 MSF script hashes against the interpreter.

The following x86-64 Linux run reports the median [minimum–maximum] of seven alternating samples in microseconds per operation or whole script. Only matching inputs are timed. Times include conversion through the binding, including copies, and JS task scheduling for track scripts. The Lite and IETF codec rows skip materializing message values in JS on the Wasm side. This run predates the JSON iterator fix and includes block conversion and copying member bytes. MSF compares structured init operations with JS catalog decoding or encoding, including serialization.

| Operation or script, µs | WasmGC package, Node / Bun / Chromium | `moq/js`, Node / Bun / Chromium |
|---|---:|---:|
| Auth root validation | 4.66 [4.55–6.93] / 2.00 [1.78–2.72] / 6.13 [4.77–9.38] | 0.38 [0.37–0.71] / 0.33 [0.31–0.62] / 1.07 [0.80–3.16] |
| Auth grant conversion and validation | 191.1 [161.5–365.3] / 260.7 [153.8–320.2] / 140.1 [118.2–379.1] | 6.05 [4.65–10.2] / 6.96 [4.44–8.64] / 5.07 [4.83–6.92] |
| Auth scope authorization | 93.2 [86.2–141.5] / 186.3 [182.1–202.6] / 146.3 [136.1–237.8] | 10.1 [9.34–11.9] / 33.3 [28.6–35.4] / 13.3 [12.9–45.1] |
| Mux timestamp conversion | 2.66 [2.04–3.04] / 2.77 [2.33–3.81] / 2.23 [1.99–2.43] | 0.040 [0.036–0.044] / 0.061 [0.058–0.062] / 0.053 [0.047–0.060] |
| Mux fragment decoding | 11.6 [8.12–15.5] / 13.0 [10.5–25.4] / 11.7 [10.2–21.7] | 2.03 [1.85–2.67] / 5.16 [4.80–7.60] / 3.09 [2.82–4.08] |
| Lite07 datagram encoding | 121.5 [97.7–776.9] / 470.2 [238.7–509.2] / 156.5 [123.5–407.7] | 1.00 [0.79–1.05] / 5.13 [2.36–6.64] / 4.11 [2.86–22.8] |
| Lite codec round trip | 10.5 [8.37–12.4] / 13.8 [11.2–15.0] / 12.3 [7.18–12.9] | 19.0 [15.4–47.6] / 52.2 [41.3–58.8] / 53.3 [40.2–127.1] |
| IETF codec round trip | 9.45 [7.71–10.8] / 13.7 [11.1–16.4] / 12.2 [11.1–23.2] | 12.4 [9.81–17.6] / 39.6 [27.2–110.3] / 51.7 [41.4–54.3] |
| QMux varint construction and access | 1.45 [1.38–1.56] / 3.43 [2.92–17.8] / 2.44 [2.06–7.84] | 0.011 [0.009–0.013] / 0.040 [0.039–0.14] / 0.014 [0.013–0.15] |
| Affected paths per route change | 45.6 [31.1–61.3] / 214.9 [68.0–407.8] / 112.9 [59.3–234.6] | 7.92 [7.52–9.90] / 43.3 [35.7–234.7] / 17.1 [9.94–22.3] |
| Track subscription script | 87.9 [74.1–170.5] / 141.3 [126.8–287.7] / 176.0 [130.0–271.9] | 240.0 [167.7–743.7] / 485.1 [340.3–639.5] / 510.3 [274.5–1,391.4] |
| Track datagram script | 175.2 [168.1–210.7] / 431.0 [404.1–553.1] / 368.9 [283.9–428.2] | 162.6 [150.3–177.2] / 264.6 [175.9–401.9] / 520.8 [369.6–998.1] |
| Track late-group script | 274.1 [254.5–297.3] / 587.1 [556.6–711.4] / 479.7 [347.5–1,108.9] | 1,471.4 [1,254.3–1,634.2] / 2,405.4 [1,695.7–3,684.4] / 4,108.5 [2,625.5–4,405.8] |
| JSON snapshot script | 460.3 [398.9–719.4] / 1,012.2 [841.1–1,150.4] / 640.2 [464.8–848.6] | 23.5 [21.3–30.1] / 45.6 [41.8–104.1] / 30.7 [24.8–55.8] |
| JSON window script | 594.2 [452.3–747.3] / 988.2 [852.3–1,307.7] / 890.2 [489.0–1,720.3] | 27.0 [20.8–53.7] / 37.9 [33.2–92.1] / 47.5 [29.1–68.0] |
| JSON stream script | 99.1 [77.3–199.0] / 113.5 [97.5–121.8] / 91.4 [84.2–266.5] | 3.50 [2.42–3.90] / 4.79 [3.53–9.08] / 7.18 [5.13–8.65] |
| MSF init resolution | 28.3 [24.4–61.3] / 71.1 [64.5–97.5] / 62.1 [42.3–104.7] | 5.22 [4.61–9.80] / 15.4 [11.1–25.1] / 10.6 [9.26–16.5] |
| MSF init deduplication | 8.86 [8.47–12.4] / 29.0 [20.1–58.2] / 13.3 [10.3–22.7] | 3.23 [3.11–3.41] / 7.42 [5.82–30.8] / 7.42 [6.62–13.8] |
| MSF track selection | 39.8 [32.0–58.3] / 72.2 [66.5–81.2] / 70.3 [59.6–140.5] | 0.37 [0.30–0.54] / 0.58 [0.50–0.76] / 2.12 [0.42–3.18] |

At `gc V1 -O3`, the recorded `moq_wire` exports take 251,013 gzipped bytes and all exports take 278,342, each including 415 bytes of benchmark glue. The following package sizes count the Wasm alone and the sum of the three separately compressed runtime files, including Wasm, before application bundling.

| `moq_wire` package | gzipped Wasm bytes | gzipped runtime bytes |
|---|---:|---:|
| Read | 53,311 | 62,727 |
| Read and write | 71,464 | 81,055 |

With only the seven kinds that a player needs, an experiment since deleted got reading and writing down to 43,876 bytes of Wasm, still more than 40 kB. So [#173](https://github.com/kixel-ai/rattle2/issues/173) stays open for [measurement after subtype-enum lowering](../quest/m14/wasmgc-subtype-enums.md) before deciding whether to split the entry points.

`just gc-bench` compares hybrid WasmGC with [`mir2llvm`](mir2llvm.md#beside-mir2wasmgc-and-mir2rs), `mir2rs` and the handwritten varints of [`moq/js`](https://github.com/moq-dev/moq/tree/main/js/net), and stops if any two answers differ. The tables below preserve the [2026-12-25 measurements](https://github.com/kixel-ai/rattle2/commit/7fa5952876265cce643dd431fda313fd9f997c3e) on a shared ARM server and [the second run for `moq_auth` and `moq_wire`](https://github.com/kixel-ai/rattle2/commit/86f5a355c811945b57133aef05fe9436be759d47). They include the retired `mir2js` and pure WasmGC backends. The gzipped bytes include the JavaScript to load each module, for the exports they share. Those of `mir2rs` have no JavaScript for its objects yet, and those need a `free`.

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

- **The linear memory earns its place.** JavaScript has no way to copy a whole array into the garbage collector's, so pure modules paid up to 65 times as much for the copy.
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

## A compiler written in Rattle

[`mir2wasm`](https://github.com/kixel-ai/rattle2/blob/70d23f4322736171a484aa692c43f1f4241a4123/rattle/mir2wasm/README.md), a concluded spike, compiled MIR to WebAssembly without `rustc` or LLVM. Rattle proved that its modules were valid, and that they computed what the MIR says for functions without floats, trusting its parser and our semantics of WebAssembly. Its code was 1.4 to 2 times slower than LLVM's best, and closures, `u128`, atomics and more were missing. So it shipped nothing, and nothing here proves or tests it now.
