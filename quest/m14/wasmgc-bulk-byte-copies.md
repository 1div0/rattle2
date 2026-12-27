# [S] Bulk byte-copy exports for mir2wasmgc web bindings

## Goal

Emit bounded bulk byte-copy exports between WasmGC `u8` arrays and linear memory in [`mir2wasmgc`](/mir2wasmgc/Cargo.toml), and use them in [`mir2wasmgc/web.mjs`](/mir2wasmgc/web.mjs) so explicit byte-list conversions (`copyIn`, `copyOut` returning `Uint8Array` for byte lists, `copyInto`, and `decode`) cost one Wasm call and one `Uint8Array` copy per transfer instead of one Wasm call per byte.

Non-goals: making byte conversions implicit (costly conversions stay explicit per [`AGENTS.md`](/AGENTS.md)), adding bulk exports for non-byte element types (keep the existing per-element `load`/`store` path), or changing Rattle's MIR or `.rt` crates.

Proven vs tested: Rattle proves 64-bit MIR; `mir2wasmgc`, its generated bulk-copy exports, and [`mir2wasmgc/web.mjs`](/mir2wasmgc/web.mjs) are **tested** only against Rattle's interpreter and native bindings.

## Plan

### Problem

- [`mir2wasmgc/web.mjs`](/mir2wasmgc/web.mjs) (`copyIn`, `copyOut`, and `copyInto`, plus `copyBytes` in [#480](https://github.com/kixel-ai/rattle2/pull/480)) crosses the JS↔WasmGC boundary one byte per Wasm call because JavaScript cannot index WasmGC arrays directly.
- Measured by `just snek-ffi-javascript-measure` in [#480](https://github.com/kixel-ai/rattle2/pull/480) (Node 24) on 1,200-byte payloads: 86 µs to copy a frame out of `slab` and 196 µs to write a datagram vs 2.5 µs and 3.9 µs in the native addon (~20–50× slower).
- [`Describer::memory`](/mir2wasmgc/src/describe.rs) currently emits only single-element `load` and `store` exports, even though [`Emitter::copy_linear`](/mir2wasmgc/src/memory.rs) (already called by [`Entry::shell`](/mir2wasmgc/src/host.rs)) already lowers bulk copies between `Place::Elements` and `Place::Linear`.

### Implementation

Decided 2026-12-27 (maintainer):
- ✅ Add optional `u8`-only `load_bytes`/`store_bytes` fields to `describe::Memory` in `index.json` (rejected: strided bulk exports for every scalar leaf; fixed-name exports outside the description).
- ✅ Return `Uint8Array` directly from `copyOut` for byte lists (the web API is not public yet, so the break is fine; rejected: keeping `number[]` via `Array.from`).

1. **WasmGC bulk byte-copy exports ([`mir2wasmgc/src/describe.rs`](/mir2wasmgc/src/describe.rs)):**
   - Extend `describe::Memory` with `load_bytes: Option<String>` and `store_bytes: Option<String>`.
   - In `Describer::memory`, emit them only when `emitter.is_hybrid` (drop this guard if [`retire-wasmgc-pure-mode.md`](/quest/m14/retire-wasmgc-pure-mode.md) has already landed), `lead` is `Lead::Elements(array)`, and the element shape is `Shape::Leaf(Leaf::Int(Int::U8))`. Leave them `None` for all other element types and memory kinds.
   - Export signatures (both take `(block: (ref null $array), array_offset: i32, linear_addr: i32, count: i32) -> ()`, matching `Lead::Elements` pointer `[block, index]` plus linear address and byte count):
     - `load_bytes(block, array_offset, linear_addr, count)`: copies `count` bytes from GC `block[array_offset .. array_offset + count]` into linear memory `[linear_addr .. linear_addr + count]`.
     - `store_bytes(block, array_offset, linear_addr, count)`: copies `count` bytes from linear memory `[linear_addr .. linear_addr + count]` into GC `block[array_offset .. array_offset + count]`.
   - **Atomic bounds checks in Wasm (before touching memory):**
     1. Reject `count < 0` (`I32LtS(count, 0)` → `Unreachable`).
     2. If `count == 0`, return immediately without dereferencing `block` so zero-length slices/vecs with a null GC array ref do not trap on `array.len`.
     3. Reject null GC array (`ref.is_null(block)` → `Unreachable`), negative `array_offset` (`I32LtS(array_offset, 0)` → `Unreachable`), or out-of-bounds GC range without `i32` wraparound: let `len = array.len(block)` and trap if `I32GtU(array_offset, len)` or `I32GtU(count, I32Sub(len, array_offset))`.
     4. Reject out-of-bounds linear range without `i32` wraparound: compute `linear_end = i64.add(i64.extend_i32_u(linear_addr), i64.extend_i32_u(count))` and `mem_bytes = i64.shl(i64.extend_i32_u(memory.size(0)), 16)`, trapping if `I64GtU(linear_end, mem_bytes)`.
     5. Delegate the copy to [`Emitter::copy_linear`](/mir2wasmgc/src/memory.rs) with `Place::Elements { array, block, index: array_offset }` and `Place::Linear(linear_addr)`. All bounds hold before the first byte moves, so any failure traps atomically.
   - Once [#496](https://github.com/kixel-ai/rattle2/pull/496) lands, `describe::contract` hashes the serialized `Description` JSON, so the new `Memory` fields are automatically covered by the `index.wasm`/`index.json` contract check.

2. **Single-call JS staging and explicit conversions ([`mir2wasmgc/web.mjs`](/mir2wasmgc/web.mjs)):**
   - Add an internal staging helper that places a transient linear-memory buffer at `at = Math.ceil(Math.max(reserved, scratch, explicitEnd) / 16) * 16` above all live `region()`/`reserve()`/`copy()` ranges, growing `own.memory` only if `at + length > own.memory.buffer.byteLength` (failing with `RangeError` if `at + length > 2 ** 32`). Do not advance `reserved`, `scratch`, or `explicitEnd`, and do not invalidate live temporary regions. (If [#480](https://github.com/kixel-ai/rattle2/pull/480) has moved region state into `shared.mjs`, expose an internal high-water helper from `regions()` so `web.mjs` stays synchronized with `reserved`/`scratch`/`explicitEnd`.)
   - **Aliasing and detach safety:** when `source` is a `Uint8Array` backed by `own.memory.buffer` (e.g., `region.bytes`), snapshot `source = source.slice()` before calling `own.memory.grow(...)` whenever growth is needed, because `memory.grow` detaches the previous `ArrayBuffer`.
   - **Strict input normalization (fail before mutating Wasm):**
     - If `source instanceof Uint8Array`, validate `source.byteLength <= 0x7fff_ffff` directly with no per-byte JS loop.
     - Otherwise (e.g., `number[]` iterables like `[7, 8]`), materialize and validate every element against `u8` (`scalar`/`check`) into a `Uint8Array` first so out-of-range or non-integer values throw `RangeError` without silent truncation or Wasm mutation.
     - For `copyIn` on `String`/`&str` (`t.string || t.text`), run UTF-8 validation (`utf8.decode`/`decode`) before allocating the GC array or calling `store_bytes`.
   - **Bulk paths when `memory.store_bytes` / `memory.load_bytes` is present:**
     - `copyIn(of, source)`: normalize/validate bytes (and UTF-8 for strings) before touching Wasm, allocate the GC array with `invoke(memory.new, bytes.byteLength)`, stage and call `invoke(memory.store_bytes, ...pointer, at, bytes.byteLength)` (skipping staging for length 0), then wrap `invoke(list.make, ...pointer, BigInt(bytes.byteLength))`.
     - `copyInto(token, source)`: normalize and validate `source` into a `Uint8Array` **first**, before calling `get(token)` or checking borrows (matching `web.mjs`'s no-callbacks-after-validation invariant, so a reentrant iterable cannot expire the `&mut [u8]` loan before `store_bytes`), then validate `item` (`!item.readOnly && writable.includes(item.of)`), split `token` to obtain `[block, offset]` and `cap = pointer.pop()`, reject `bytes.byteLength > cap` with `RangeError("too many bytes")` before touching memory, and stage + call `invoke(memory.store_bytes, ...pointer, at, bytes.byteLength)`. Short buffers write only the leading `bytes.byteLength` bytes, matching existing semantics.
     - `copyOut(token)` (and `decode` in `bind()`): validate `item`, split `token` to obtain `[block, offset]` and `length`, validate `length <= 0x7fff_ffff`, stage `[at, at + length)`, call `invoke(memory.load_bytes, ...pointer, at, length)`, and return an independent JS-owned `Uint8Array` via `new Uint8Array(own.memory.buffer, at, length).slice()` directly (never returning a view into `own.memory.buffer`, and with no intermediate JS `Array`). Consume `token` (`handles.delete(token)` and end `item.loan`) only after validation succeeds. `decode` passes `copyOut(checked(value))` straight to `TextDecoder` without `Uint8Array.from(...)`. Once [#480](https://github.com/kixel-ai/rattle2/pull/480) has landed, its `copyBytes`/`decode` no longer need a separate bulk path (`copyBytes` simply validates that the handle is a byte list and delegates to `copyOut`, or collapses into `copyOut` if native bindings match).
   - **TypeScript declarations and `copyOut` callers ([`snek-ffi/src/typescript.rs`](/snek-ffi/src/typescript.rs), [`mir2wasmgc/tests/consumer.mts`](/mir2wasmgc/tests/consumer.mts), [`mir2wasmgc/tests/web.mjs`](/mir2wasmgc/tests/web.mjs), `parity/js/`):**
     - In [`snek-ffi/src/typescript.rs`](/snek-ffi/src/typescript.rs), update `Api.copyOut(value: Owned)` to return `Field[] | Uint8Array`, and emit `Uint8Array` as the return type of `Type::List` `split` methods when the element is `Type::Integer(8, false)` (`u8`) and `!text` (updating `snek-ffi/src/typescript/test.rs` snapshots accordingly).
     - Update [`mir2wasmgc/tests/consumer.mts`](/mir2wasmgc/tests/consumer.mts) (`Vec_u8.split(...)` typed as `Uint8Array` instead of `U53[]`), [`mir2wasmgc/tests/web.mjs`](/mir2wasmgc/tests/web.mjs) (pass `copyOut` directly to `TextDecoder` without `Uint8Array.from`), and any `parity/js/` callers (`json.ts`, `cores.ts`, `wire.ts`) that wrapped `api.copyOut(...)` in `Uint8Array.from(...)` or typed it as `number[]`.
   - **Docs for memory growth:** update the `region` comment in [`mir2wasmgc/web.mjs`](/mir2wasmgc/web.mjs) and the corresponding [`README.md`](/README.md) note to state that any bulk byte-copy conversion (`copyIn`, `copyOut`, `copyInto`, `decode`) may grow linear memory and detach cached `region.bytes` views, so `.bytes` must be reacquired afterward.
   - Keep the existing per-element `load`/`store` path unchanged for all non-`u8` lists and whenever `load_bytes`/`store_bytes` is absent.

### Verification

- **Unit and boundary tests ([`mir2wasmgc/tests/web.mjs`](/mir2wasmgc/tests/web.mjs), [`mir2wasmgc/tests/web.rs`](/mir2wasmgc/tests/web.rs)):**
  - Test `copyIn`, `copyOut` (asserting `instanceof Uint8Array` for byte lists and `Array.isArray` for non-byte lists), and `copyInto` at 0, 1, 15, 16, 1,200, and multi-page (>64 KiB) lengths, including non-zero GC array offsets (sub-slices of a `Vec<u8>` or `StreamSlab`).
  - Test aliasing and lifetime isolation: pass `region.bytes` to `copyIn`/`copyInto` with and without triggering `memory.grow()`, and mutate caller `Uint8Array`s and live `region`/`reserve`/`copy` buffers afterward to confirm no view into `own.memory.buffer` escapes and no live region is clobbered.
  - Test failure atomicity and direct Wasm bounds: oversized `copyInto` leaves destination bytes untouched; invalid UTF-8 in `copyIn` throws without allocating/mutating; out-of-range iterable items (`-1`, `256`, `1.5`) throw `RangeError`; direct calls to `load_bytes`/`store_bytes` with negative `count`, negative `array_offset`, `array_offset + count > array.len` (including `i32` wraparound such as `0x7fff_ffff + 2`), null array with `count > 0`, or `linear_addr + count > memory.size` all trap without modifying destination bytes; `count == 0` with a null array succeeds as a no-op.
  - Confirm byte-for-byte and error parity on `slab` frames and `moq_wire` datagrams against the interpreter replay and native suites.
- **Measurement and CI:**
  - Benchmark 64 B, 1,200 B, and 64 KiB payloads in Node (using `just snek-ffi-javascript-measure` if [#480](https://github.com/kixel-ai/rattle2/pull/480) has landed, or `mir2wasmgc` Node/browser timings) and confirm the bulk path cuts 1,200 B copy latency from 86–196 µs down to single-digit µs end to end. Once [#480](https://github.com/kixel-ai/rattle2/pull/480) has landed, refresh its [`README.md`](/README.md) measurement table and per-byte copy sentence and revisit the `all.pop()` exclusion in `snek-ffi/javascript/measure.mjs`.
  - Run `just ci` (`nix develop --command quest gate just ci`).

## Closes

- [snek js: a list of bytes crosses one byte at a time, 86 to 196 µs for 1,200 bytes](https://github.com/kixel-ai/rattle2/issues/502)

## Related

- [Retire mir2wasmgc pure-WasmGC mode and collapse 4-mode test matrix](/quest/m14/retire-wasmgc-pure-mode.md) - removes pure-mode modules without `own.memory`; guard bulk exports on `emitter.is_hybrid` until it lands
- [Eliminate silent WasmGC host-to-GC slice copies, strip test exports, and add WebCodecs RegionPool](/quest/m14/wasmgc-zero-copy-diagnostics.md) - complementary zero-copy work in `mir2wasmgc/web.mjs` and `mir2wasmgc/src/host.rs`
- [feat(snek-ffi): write bindings for Node and React Native](https://github.com/kixel-ai/rattle2/pull/480) - introduces `copyBytes`, `shared.mjs` `regions()`, and `just snek-ffi-javascript-measure`
- [Fix WasmGC Region element-stride and ABI contract!](https://github.com/kixel-ai/rattle2/pull/496) - also modifies `mir2wasmgc/web.mjs` and `mir2wasmgc/src/describe.rs`

## Hosts

- linux - runs `mir2wasmgc` Rust and JS/WasmGC suites from fetched MIR
- macos - `mini`, for JS engine checks
