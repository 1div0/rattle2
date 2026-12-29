# [M] Harden web.mjs memory views, RegionPool, index.json verification, and stable snek-ts naming

## Goal

Eliminate five verified memory-safety, contract-integrity, and API-stability flaws in [`mir2llvm/web.mjs`](/mir2llvm/web.mjs), [`mir2llvm/src/web`](/mir2llvm/src/web), and [`snek-ts`](/snek-ts) affecting downstream web consumers (`moq`, `metrics`, `kodecs`):

1. **Remove mutable linear-memory views (`api.view`) and fix Web-vs-Native `view()` inversion:** stop `api.view(handle)` (`bytesIn`) from returning a raw mutable `Uint8Array` into Wasm linear memory over `String`/`&str`, `readOnly` slices, and across `dispose()`/`arena` (where writes corrupt `wasm32.c`'s intrusive `struct Free.next` / `struct State *before` free lists!), and resolve the inverted `api.view()` signature clash between Web (`Owned -> Uint8Array`) and Native (`Uint8Array -> Region`).
2. **Enforce `Region` loan exclusivity (removing raw `region.bytes`), `copyInto` loan invalidation, revocable `RegionPool` tokens, and ZST `copyIn` bounds:** remove the cached mutable `region.bytes` getter (which cannot stop writes through a `Uint8Array` captured before a loan!) in favor of checked `region.write(bytes, offset)` (refusing writes while any loan over that range is active) and `region.readBytes()` (returning a copy); call `ends(item)` in `copyInto`; mint a fresh revocable token on each `RegionPool.acquire()` (plus `[Symbol.dispose]()` and forbidding direct `api.release()` on pooled slots); and enforce `count <= 0x7fff_ffff` in `copyIn` even when `stride === 0`.
3. **Cryptographically verify full `index.json` against `index.wasm`:** stop `web.mjs` from checking only the unauthenticated `contract` string field inside `index.json` (which currently allows modifying `opaque`, `private`, `layouts`, or `bindings` without detection!).
4. **Make `snek-ts` generated TS/JS names release-stable and hide untyped numeric `Api` hatches:** eliminate global collision-dependent renaming (`brands[base] > 1`, `owners > 1`, encounter-order `_2`/`_3` layout suffixes) where adding an export in a minor release silently renames existing TypeScript interfaces and runtime JS paths, and remove untyped numeric `make(number)` / `copyIn(number)` / `call(string)` from public `Api`.

Non-goals: moving `mir2llvm::web` onto `ExportSchema` or deleting hardcoded crate renames (already in PR `#641` / [`web-on-rattle-lower-export-schema.md`](/quest/m9/web-on-rattle-lower-export-schema.md)), moving `wasm32.c` internals into proven Rattle (owned by [`mir2llvm-wasm32-runtime-in-rattle.md`](/quest/m12/mir2llvm-wasm32-runtime-in-rattle.md)), or multi-crate bulk typed-array returns (`#648`/`#649`).

## Plan

Decided 2026-12-28 (afk, /quest-afk):
- ✅ Delete raw long-lived mutable `api.view(handle)` and raw `region.bytes` from `web.mjs` completely (callers use `copyBytes(handle)` / `copyText(handle)`, `region.readBytes()`, and loan-checked `region.write(bytes, offset)` so no cached `Uint8Array` view can mutate lent memory after a borrow begins or survive `dispose()`/`arena`), AND rename Native's `api.view(Uint8Array): Region` to `api.borrowBytes(Uint8Array): Region` so Web and Native never give opposite semantics to the same method name (rejected: keeping mutable `api.view(handle)` with a prose warning; keeping a throwing `region.bytes` getter that a pre-loan `const b = region.bytes` silently bypasses; keeping inverted `api.view()` signatures between Node and Web).
- ✅ Verify the exact canonical `index.json` bytes (including `schema`, `bindings`, `opaque`, `layouts`, and a `WEB_ABI_VERSION` constant) via full 256-bit SHA-256 against the `snek.contract` custom section in `index.wasm` (or embed the canonical JSON directly in a Wasm custom section so `index.json` cannot diverge at all) (rejected: hashing only `description` truncated to 64 bits and trusting an unverified `contract` field inside `index.json`).
- ✅ Replace global collision-counting in `snek-ts` with deterministic, stable qualified names (and explicit `[js.names]` overrides if short aliases are desired) and lock generated `.d.ts` + binding paths so additive exports never rename existing public TS types or JS paths (rejected: keeping global collision counters that break callers on additive releases).

Implementation steps:

1. **Remove mutable `api.view` and harden `Region`, `copyInto`, `RegionPool`, and `copyIn` ([`mir2llvm/web.mjs`](/mir2llvm/web.mjs), [`mir2llvm/src/web/typescript.rs`](/mir2llvm/src/web/typescript.rs), [`snek-ffi/src/native.rs`](/snek-ffi/src/native.rs), [`snek-ffi/src/native/native.mjs`](/snek-ffi/src/native/native.mjs)):**
   - Remove `view: bytesIn` from the exported `web.mjs` API (keeping internal `bytesIn` private for `copyBytes`/`copyOut`/`copyInto`). Update in-repo tests/benchmarks to use `copyBytes` / `copyInto` (and align Native's `api.view(Uint8Array)` -> `api.borrowBytes(Uint8Array)` so Web and Native `Api` surfaces agree).
   - Remove the raw mutable `region.bytes` getter from `Region` (which cannot prevent mutation through a `Uint8Array` saved before a loan begins, updating `mir2llvm/tests/web/binding.mjs:110` accordingly) and replace it with `region.write(source, offset = 0)` (checking active loan counts on the region and throwing `TypeError` while any live handle borrows from it) and `region.readBytes()` (returning a fresh `Uint8Array` copy).
   - Call `ends(item)` inside `copyInto(token, source)` (`web.mjs:630-637`) so handles borrowing from `token` are invalidated before overwriting bytes.
   - Refactor `RegionPool` (`web.mjs:673-700`): `acquire()` mints a fresh revocable token delegating to the underlying reservation; `release(slot)` revokes that token in `ranges` (failing any stale holder immediately) before returning the slot to `#free`; add `[Symbol.dispose]()` releasing all reservations; forbid calling `api.release(slot)` directly on pool-managed tokens.
   - In `copyIn` (`web.mjs:570-597`), check `count <= 0x7fff_ffff` unconditionally before `needed(count)` so `stride === 0` ZST slices cannot exceed `isize::MAX`.

2. **Authenticate full `index.json` against `index.wasm` ([`mir2llvm/src/web/package.rs`](/mir2llvm/src/web/package.rs), [`mir2llvm/web.mjs`](/mir2llvm/web.mjs)):**
   - Either embed the canonical JSON metadata directly inside a Wasm custom section (eliminating the separate tamperable `index.json` file entirely for runtime loading!) OR compute a full 256-bit SHA-256 over the exact serialized `index.json` bytes + `WEB_ABI_VERSION` and verify the exact hash of the raw `index.json` bytes against `snek.contract` inside `web.mjs` before `JSON.parse`. (Prefer embedding canonical JSON in a Wasm custom section — fewer files, zero skew possible — while keeping `index.json` only if needed for offline inspection/locking.)

3. **Stabilize `snek-ts` naming and hide untyped numeric `Api` escape hatches ([`snek-ts/src/lib.rs`](/snek-ts/src/lib.rs)):**
   - Remove global collision-counting (`brands[base] > 1`, `owners > 1`) and encounter-order `_2`/`_3` layout suffixes (`snek-ts/src/lib.rs:256-312`); derive deterministic, module-qualified names (or stable crate+type names with fail-closed collision errors rather than silent renames) so adding a new export never changes an existing type's TS name or JS path.
   - Remove or symbol-hide untyped numeric `make(type: number, ...)`, `copyIn(type: number, ...)`, and `call(path: string, ...)` from the public TypeScript `Api` interface (`snek-ts/src/lib.rs:64-73`).

4. **Verification (proven vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged; `web.mjs`, `wasm32`, and `snek-ts` are **tested only**.
   - **Tested only:** Add Node/Bun/Web regression tests in [`mir2llvm/tests/web.rs`](/mir2llvm/tests/web.rs), [`mir2llvm/tests/`](/mir2llvm/tests), and [`snek-ts/src/test.rs`](/snek-ts/src/test.rs) covering: (a) `api.view` and raw `region.bytes` removed so `String`, `readOnly` slices, and lent regions cannot be mutated from JS, (b) `region.write(...)` throwing while a borrowed handle is live and succeeding after disposal, (c) `copyInto` invalidating derived borrowed handles, (d) stale `RegionPool` token throwing after `release()` and `RegionPool[Symbol.dispose]()` releasing memory, (e) ZST `copyIn` with `count > 0x7fff_ffff` throwing `RangeError`, (f) tampering with `opaque`/`layouts`/`bindings` in `index.json` (if retained) failing load, and (g) adding a colliding type export in `snek-ts` leaving existing exported TS interface names and JS paths unchanged. Update [`docs/mir2llvm.md`](/docs/mir2llvm.md) and [`docs/snek-ffi.md`](/docs/snek-ffi.md) for the removed `api.view`/`region.bytes` and renamed `api.borrowBytes`, file downstream migration issues in affected repos (`moq-dev/moq`, `moq-dev/metrics`, `moq-dev/kodecs`) per [`AGENTS.md`](/AGENTS.md), and run `just llvm-web`, `just snek-ffi-javascript`, and `just ci`.

## Related

- [Move mir2llvm::web onto ExportSchema and replace hardcoded JS crate renames](/quest/m9/web-on-rattle-lower-export-schema.md) - sibling `mir2llvm::web` refactor
- [Move wasm32.c 128-bit helpers, byte comparison, and allocator logic into proven Rattle](/quest/m12/mir2llvm-wasm32-runtime-in-rattle.md) - hardens the Wasm linear-memory allocator beneath `web.mjs`
- [Fail closed on snek release bump policy ceilings, archive attestation, and Rattle/FFI semver coverage](/quest/m20/fail-closed-release-policy-and-semver-coverage.md) - locks JS/TS web surfaces in `api.json`

## Hosts

- linux - runs `just llvm-web`, `just snek-ffi-javascript`, `snek-ts` tests, and `just ci`
