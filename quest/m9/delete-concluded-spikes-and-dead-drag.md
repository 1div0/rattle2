# [S] Delete concluded spikes, fallible_collections, and stale cache/JS drag

## Goal

Delete ~35k lines of concluded/superseded spikes and stale maintenance drag — `rattle/mir2wasm` + `rattle/wasm`, `rattle/stdlib32`, `rattle/aac_{bits,dsp}_spike` + `parity/aac`, `rattle/h264_{mc,cabac}_spike`, `rattle/fallible_collections` (0 callers, superseded by closed [`kixel-ai/rattle#3`](https://github.com/kixel-ai/rattle/issues/3)), stale `nix/rattle-root.nix` cache-key coupling, duplicate `parity/js/qmux.ts`, and `mir2wasmgc/examples/translate.rs`'s hardcoded `"player"` AST hack — while preserving concise historical takeaways in `docs/` where referenced.

Non-goals: deleting active ungraduated shadow ports (`moq_*`, `kuic_*`, `kodecs_*`, owned by their `graduate`/`retire-*` quests), deleting `nix/rattle-root.nix` itself while `rattle/sandbox.sh` still uses it for untrusted third-party corpora, or deleting `rattle/flate` / `rattle/native_relay`.

## Plan

Decided 2026-12-27 (maintainer, `/quest-plan`):
- ✅ Delete concluded spikes (`mir2wasm`+`wasm`, `stdlib32`, `aac_*_spike`+`parity/aac`, `h264_*_spike`) AND `rattle/fallible_collections` (`#457`, 0 callers, superseded by closed `kixel-ai/rattle#3`), plus stale `nix/rattle-root.nix` cache coupling and duplicate JS harnesses (`parity/js/qmux.ts`, `mir2wasmgc/examples/translate.rs` `"player"` hack) (rejected: keeping `fallible_collections` frozen until `kixel-ai/rattle#3` is pinned in `snek.toml`; keeping concluded spikes as permanent in-tree archives).

1. **Migrate live fixtures/callers before deleting concluded spikes & `rattle/fallible_collections`**
   - **Preserve live test/benchmark coverage before removing `h264_mc_spike`, `stdlib32`, and `mir2wasm`:**
     - Borrow-aliasing web test ([`mir2wasmgc/tests/web.rs:260-268`](/mir2wasmgc/tests/web.rs#L260-L268) `aliases`, currently using `h264_mc_spike::scalar_chroma`): add an equivalent minimal `&[u8]`/`&mut [u8]` slice-aliasing fixture function in [`rattle/boundary`](/rattle/boundary) and repoint `web.rs:260-268` (plus `mir2wasmgc/tests/web.mjs` if referenced) to `boundary`.
     - SIMD clamp-narrow (`packuswb`/`sqshrun`) and rounding-average (`pavgb`/`urhadd`) assembly check ([`mir2rs/tests/sets.rs:243`](/mir2rs/tests/sets.rs#L243)): move a minimal 20-line clamp+mean vector kernel into [`rattle/wire_simd`](/rattle/wire_simd) and repoint `sets.rs:243` (and update [`quest/m13/per-function-simd-dispatch.md`](/quest/m13/per-function-simd-dispatch.md) to benchmark `h264_transform` / `wire_simd` / `rbsp` and [`quest/m13/safe-abi-ergonomics.md`](/quest/m13/safe-abi-ergonomics.md) to drop the `h264_cabac_spike` mention, plus update comments in [`mir2rs/tests/runs.rs:703,816`](/mir2rs/tests/runs.rs#L703)).
     - `snek inspect wide` catalog ([`snek/src/wide.rs:9`](/snek/src/wide.rs#L9) reading `rattle/stdlib32/catalog.txt` and [`snek/src/cmd/inspect.rs:19`](/snek/src/cmd/inspect.rs#L19)): move `rattle/stdlib32/catalog.txt` to `snek/src/wide_catalog.txt` (or embed via `include_str!`) before deleting `rattle/stdlib32/` so `snek inspect wide` keeps working cleanly.
     - `mir2wasmgc` `comb`/`varint` Rust-Wasm benchmark crates ([`mir2wasmgc/bench/run.py:120`](/mir2wasmgc/bench/run.py#L120), [`mir2wasmgc/bench/src/lib.rs:2`](/mir2wasmgc/bench/src/lib.rs#L2)): move the tiny `comb`/`varint` benchmark shims from `rattle/mir2wasm/bench/` into `mir2wasmgc/bench/` before deleting `rattle/mir2wasm/`.
   - **Delete concluded spikes & `rattle/fallible_collections`:**
     - Remove `rattle/mir2wasm`, `rattle/wasm`, `rattle/mir2wasm.sh` (19.4k lines — *"ships nothing"*), `rattle/stdlib32` (1.1k lines — failed 32-bit stdlib spike), `rattle/aac_bits_spike`, `rattle/aac_dsp_spike`, `parity/aac` (6.6k lines — `moq-dev/kodecs#694` is open), `rattle/h264_mc_spike`, `rattle/h264_cabac_spike`, `parity/h264_decoder` (4.1k+ lines — `moq-dev/kodecs#690` is open), and `rattle/fallible_collections` (3.9k lines — 0 callers, superseded by closed `kixel-ai/rattle#3`).
     - Remove corresponding `generated/*` crates, workspace members in [`Cargo.toml`](/Cargo.toml), test entries/paths in [`quest.toml`](/quest.toml), `.gitattributes` `rattle/mir2wasm/modules/**`, recipes in [`just/spikes.just`](/just/spikes.just), [`just/parity.just:44`](/just/parity.just#L44) (`h264-cabac`), and [`just/bench.just:78`](/just/bench.just#L78) (`mir2wasm-bench`), test doc reference in [`snek/src/chains/test.rs:167`](/snek/src/chains/test.rs#L167), `oxideav` / `h264-decoder` pins and `"stdlib32"` from `skipped` in [`snek.toml`](/snek.toml).
     - Update all remaining references to `fallible_collections` and deleted spikes in [`rattle/GUIDE.md`](/rattle/GUIDE.md) (lines 53, 172, 232 — pointing fallible `VecDeque`/`HashMap` advice to `kixel-ai/rattle#3`), [`.agents/skills/rattle/references/features.md`](/.agents/skills/rattle/references/features.md) (line 28), [`quest/m14/mir2llvm-wasm32-spike.md`](/quest/m14/mir2llvm-wasm32-spike.md) (line 21 — repointing the `rattle/stdlib32/README.md` link to the preserved summary in `docs/proving.md` and `kixel-ai/rattle#11`), [`quest/m16/README.md`](/quest/m16/README.md), [`quest/m16/native-quic-relay.md`](/quest/m16/native-quic-relay.md), [`quest/m12/README.md`](/quest/m12/README.md), and [`quest/README.md`](/quest/README.md).
     - Keep a short 2–3 line summary of the `stdlib32` and `mir2wasm` findings in [`docs/proving.md`](/docs/proving.md) / [`docs/mir2wasmgc.md`](/docs/mir2wasmgc.md) if any remaining link points there so no broken links remain.

2. **Remove stale `nix/rattle-root.nix` cache coupling & duplicate JS harnesses**
   - Remove `"nix/rattle-root.nix"` from [`quest.toml:23`](/quest.toml#L23) (`[repo].shell`), [`.github/workflows/armv7.yml:30`](/.github/workflows/armv7.yml#L30), and [`snek/src/tester/test.rs:466`](/snek/src/tester/test.rs#L466) so edits to the corpus-only `rattle-root` never invalidate the global dev-shell cache or trigger ARMv7 CI.
   - Delete duplicate [`parity/js/qmux.ts`](/parity/js/qmux.ts) (superseded by [`parity/js/cores.ts:234-259`](/parity/js/cores.ts#L234-L259)) and remove both the `qmux-js` recipe and its call inside `web-cores` in [`just/parity.just:74-90`](/just/parity.just#L74-L90).
   - Delete the hardcoded 7-kind `moq_wire` `"player"` MIR AST mutator (`arms.len() == 30`, indices `[0, 2, 8, 13, 14, 21, 26]`) from [`mir2wasmgc/examples/translate.rs:32-48,86-119`](/mir2wasmgc/examples/translate.rs#L32-L119), together with its callers: the `seven-read` and `player` entries in [`mir2wasmgc/bench/run.py:104-111`](/mir2wasmgc/bench/run.py#L104-L111), the `playerMessages` check in [`mir2wasmgc/bench/bench.mjs:244-276`](/mir2wasmgc/bench/bench.mjs#L244-L276), and the restricted-benchmark description in [`docs/mir2wasmgc.md`](/docs/mir2wasmgc.md) (line 157).

3. **Verification (proven vs tested)**
   - **Proven:** 64-bit MIR of updated `rattle/boundary` and `rattle/wire_simd` (`just mir --upload boundary wire_simd`).
   - **Tested only:** run `just docs`, `quest check`, `cargo test -p mir2rs --test sets`, `cargo test -p mir2wasmgc --test web`, `just web-cores`, and `nix develop --command quest gate just ci`, verifying zero broken links, zero orphaned workspace members, and intact alias/SIMD test coverage.

## Hosts

- linux - runs `just docs`, `quest check`, and `just ci`
