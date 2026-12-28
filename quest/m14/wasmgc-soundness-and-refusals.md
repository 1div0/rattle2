# [M] Close mir2wasmgc dangling-pointer, ZST-enum, static-deferral, and web-refusal soundness bugs

## Goal

Fix all verified P0/P1 soundness, compiler-panic, and web-binding refusal bugs in [`mir2wasmgc`](/mir2wasmgc) from [`#443`](https://github.com/kixel-ai/rattle2/pull/443), [`#485`](https://github.com/kixel-ai/rattle2/pull/485), [`#496`](https://github.com/kixel-ai/rattle2/pull/496), [`#499`](https://github.com/kixel-ai/rattle2/pull/499), and [`#508`](https://github.com/kixel-ai/rattle2/pull/508) so `mir2wasmgc` upholds `AGENTS.md`'s refusal rule ("never emit code that might be wrong") across every MIR construct and web export shape.

Non-goals: unified JS float/`MaybeNan` validation in `snek-ts/src/shared.mjs` (owned by [`/quest/m13/node-abi-and-js-floats.md`](/quest/m13/node-abi-and-js-floats.md)), subtype-struct enums ([`/quest/m14/wasmgc-subtype-enums.md`](/quest/m14/wasmgc-subtype-enums.md)), or deleting `parity/js/qmux.ts` / `translate.rs` `"player"` hack (owned by [`/quest/m9/delete-concluded-spikes-and-dead-drag.md`](/quest/m9/delete-concluded-spikes-and-dead-drag.md)).

## Plan

Decided 2026-12-27 (maintainer, `/quest-plan`):
- ✅ Gate this quest behind the spike of `mir2llvm -> wasm32`, which won: the maintainer [accepted](https://github.com/kixel-ai/rattle2/pull/558#issuecomment-8133626148) that it [replaces `mir2wasmgc`](/docs/mir2llvm.md#for-the-web). Since `js/auth` is decoupled behind that spike, fix these P0/P1 `mir2wasmgc` bugs only if `mir2wasmgc` survives the spike, and retire this quest alongside `mir2wasmgc` if `mir2llvm -> wasm32` wins (rejected: fixing `mir2wasmgc` immediately before the web-backend spike decides its fate).

1. **Fix nonzero dangling object pointer miscompilation (P0, `#508`)**
   - Refuse lowering nonzero `Expr::Dangling(number)` into uncounted `Lead::Object` in [`mir2wasmgc/src/emit.rs:1270-1277`](/mir2wasmgc/src/emit.rs#L1270-L1277) (or propagate `is_counted` forward across `Vars::derive` in [`vars.rs:176-184`](/mir2wasmgc/src/vars.rs#L176-L184) so nonzero dangling pointers always stay counted).
   - Consult `self.facts.first(...)` in [`mir2wasmgc/src/body.rs:1643-1649`](/mir2wasmgc/src/body.rs#L1643-L1649) (`compare`), stop folding `with_addr(0, nonzero)` to `ref.null` in [`mir2wasmgc/src/memory.rs:900-905`](/mir2wasmgc/src/memory.rs#L900-L905) (`object_at`) / `led()` / `is_same()`, preserve nonzero dangling addresses inside constant arrays in [`emit.rs:1339`](/mir2wasmgc/src/emit.rs#L1339) (`elements`), and remove the asymmetric `FactKey::Constant(..0)` kludge in [`mir2wasmgc/src/facts.rs:186-195`](/mir2wasmgc/src/facts.rs#L186-L195).
   - Add differential regression tests covering nonzero dangling object pointers across branches, loops, calls, `eq raw_pointer`, `with_addr(0, 8) == null`, and static `[RefSlice<u64>; N]`.

2. **Fix zero-sized uninhabited-variant enum panic / Wasm trap (P0, `#485`/`#508`)**
   - Treat `layout.size == 0` multi-variant enums with one inhabited ZST variant (e.g., `Result<(), Infallible>`, `Option<Infallible>`) as `form.shape = None` in [`mir2wasmgc/src/shape.rs:470-472`](/mir2wasmgc/src/shape.rs#L470-L472) (matching [`rattle-ir/src/layout.rs:325-339`](/rattle-ir/src/layout.rs#L325-L339)) and add defensive `bytes == 0` guards at [`emit.rs:1431`](/mir2wasmgc/src/emit.rs#L1431) (`count_of`), [`emit.rs:724-727`](/mir2wasmgc/src/emit.rs#L724-L727) (`allocate`), and [`body.rs:2027-2031`](/mir2wasmgc/src/body.rs#L2027-L2031) (`Intrinsic::Distance`).

3. **Close web-binding aliasing, refusal, and instance-poisoning bugs (P0/P1, `#443`/`#496`)**
   - Refuse `&mut <scalar>` in [`mir2wasmgc/src/config.rs:377`](/mir2wasmgc/src/config.rs#L377) (eliminating the `pointers.has(value)` aliasing bug and `handles.get(args[i]).values` crash at [`mir2wasmgc/web.mjs:201-206,241`](/mir2wasmgc/web.mjs#L201-L241)).
   - Reorder `_ if borrowed(element) => false` **before** `Surface::Named { .. } => !is_mut` in [`mir2wasmgc/src/config.rs:386-388`](/mir2wasmgc/src/config.rs#L386-L388) so `&[Foo<'a>]` / `&[Wrap<&T>]` are refused cleanly.
   - Refuse `&mut [T]` web exports that return a borrowed handle ([`config.rs:303-311`](/mir2wasmgc/src/config.rs#L303-L311), [`host.rs:351-366`](/mir2wasmgc/src/host.rs#L351-L366)) so returned subslice handles never silently drop writes onto a disconnected GC copy.
   - Guard `memory.new == null` / `memory.load == null` / `memory.store == null` before `invoke(...)` in [`mir2wasmgc/web.mjs:60-69`](/mir2wasmgc/web.mjs#L60-L69) (or refuse unused lent slice / ZST list exports in `config.rs`/`describe.rs:235,481-484`) so invalid binding calls never set `trapped = true`.

4. **Fix static pointer deferral (`#499`), runtime-zero bulk linear ops (`#485`), and `#508` module seams (P1/P2)**
   - In [`mir2wasmgc/src/emit.rs:894-936`](/mir2wasmgc/src/emit.rs#L894-L936), track active statics being lowered and return an explicit refusal error on cyclic immutable statics instead of stack-overflowing.
   - In [`emit.rs:1239-1250`](/mir2wasmgc/src/emit.rs#L1239-L1250) (`recast`), defer per-part rather than skipping `self.codes()` for sibling non-static pointers; at [`emit.rs:962-968`](/mir2wasmgc/src/emit.rs#L962-L968), refuse ZST statics lowered as `Lead::Object`; at [`emit.rs:1282-1288,1344-1349`](/mir2wasmgc/src/emit.rs#L1282-L1288), index the active variant's array entry instead of `part.arrays[0]`.
   - Wrap linear `I::MemoryCopy` ([`mir2wasmgc/src/memory.rs:1451-1459`](/mir2wasmgc/src/memory.rs#L1451-L1459)) and `I::MemoryFill` ([`mir2wasmgc/src/body.rs:1083-1086`](/mir2wasmgc/src/body.rs#L1083-L1086)) in `memory::some` zero-count guards so runtime-zero bulk ops on dangling linear pointers never trap.
   - Check `&& self.is_pointer(b.ty)` in `Intrinsic::Distance` ([`body.rs:1979`](/mir2wasmgc/src/body.rs#L1979)), check `address < (1 << 31)` (or refuse/trap consistently with `emit.rs:821`) in `WithAddr` ([`body.rs:2065`](/mir2wasmgc/src/body.rs#L2065)), and guard `start + length_bytes` wraparound in [`host.rs:338-348`](/mir2wasmgc/src/host.rs#L338-L348).
   - Remove the `#[path = "../src/..."]` duplicate-compilation shims in [`mir2wasmgc/examples/translate.rs:11-12`](/mir2wasmgc/examples/translate.rs#L11-L12) and [`mir2wasmgc/tests/flow.rs:6-7`](/mir2wasmgc/tests/flow.rs#L6-L7), and move the stray `rattle-ir` parser test ([`flow.rs:58-66`](/mir2wasmgc/tests/flow.rs#L58-L66)) back to `rattle-ir`.

5. **Verification (proven vs tested)**
   - **Proven:** nothing new (`mir2wasmgc` is a tested translator over Rattle MIR).
   - **Tested only:** refusal tests (`mir2wasmgc/tests/refuse.rs`), cross-engine `mir2rs` differential tests (`mir2wasmgc/tests/programs.rs`), web wrapper tests (`mir2wasmgc/tests/web.mjs`), and `just ci`.

## Hosts

- linux - runs `mir2wasmgc` Node/Bun/Chromium gate tests and `just ci`

## Required

- [Switch snek js from mir2wasmgc to mir2llvm's wasm32 target](/quest/m14/snek-js-on-mir2llvm.md) - retires this quest alongside `mir2wasmgc`

## Related

- [Fix mir2llvm Node-API cross-target ABI, unified JS MaybeNan/f32 validation, and Go/Swift kept-borrow FFI bugs](/quest/m13/node-abi-and-js-floats.md) - unifies `shared.mjs` float validation with `web.mjs`
- [Delete concluded spikes, fallible_collections, and stale cache/JS drag](/quest/m9/delete-concluded-spikes-and-dead-drag.md) - removes `translate.rs` `"player"` hack and duplicate `parity/js/qmux.ts`
