# [S] Delete concluded spikes, fallible_collections, and stale cache/JS drag

## Goal

Delete ~35k lines of concluded/superseded spikes and stale maintenance drag — `rattle/mir2wasm` + `rattle/wasm`, `rattle/stdlib32`, `rattle/aac_{bits,dsp}_spike` + `parity/aac`, `rattle/h264_{mc,cabac}_spike`, `rattle/fallible_collections` (0 callers, superseded by closed [`kixel-ai/rattle#3`](https://github.com/kixel-ai/rattle/issues/3)), stale `nix/rattle-root.nix` cache-key coupling, duplicate `parity/js/qmux.ts`, and `mir2wasmgc/examples/translate.rs`'s hardcoded `"player"` AST hack — while preserving concise historical takeaways in `docs/` where referenced.

Non-goals: deleting active ungraduated shadow ports (`moq_*`, `kuic_*`, `kodecs_*`, owned by their `graduate`/`retire-*` quests), deleting `nix/rattle-root.nix` itself while `rattle/sandbox.sh` still uses it for untrusted third-party corpora, or deleting `rattle/flate` / `rattle/native_relay`.

## Plan

Decided 2026-12-27 (maintainer, `/quest-plan`):
- ✅ Delete concluded spikes (`mir2wasm`+`wasm`, `stdlib32`, `aac_*_spike`+`parity/aac`, `h264_*_spike`) AND `rattle/fallible_collections` (`#457`, 0 callers, superseded by closed `kixel-ai/rattle#3`), plus stale `nix/rattle-root.nix` cache coupling and duplicate JS harnesses (`parity/js/qmux.ts`, `mir2wasmgc/examples/translate.rs` `"player"` hack) (rejected: keeping `fallible_collections` frozen until `kixel-ai/rattle#3` is pinned in `snek.toml`; keeping concluded spikes as permanent in-tree archives).

1. **Delete concluded spikes & `rattle/fallible_collections`**
   - Remove `rattle/mir2wasm`, `rattle/wasm` (19.4k lines — *"ships nothing"*), `rattle/stdlib32` (1.1k lines — failed 32-bit stdlib spike), `rattle/aac_bits_spike`, `rattle/aac_dsp_spike`, `parity/aac` (6.6k lines — `moq-dev/kodecs#694` is already open), `rattle/h264_mc_spike`, `rattle/h264_cabac_spike` (4.1k lines — `moq-dev/kodecs#690` is already open), and `rattle/fallible_collections` (3.9k lines — 0 callers, superseded by `kixel-ai/rattle#3`).
   - Remove corresponding `generated/*` crates, workspace members in [`Cargo.toml`](/Cargo.toml), test entries/paths in [`quest.toml`](/quest.toml), recipes in [`just/spikes.just`](/just/spikes.just), `oxideav` / `h264-decoder` pins and `"stdlib32"` from `skipped` in [`snek.toml`](/snek.toml), and update [`quest/m16/README.md`](/quest/m16/README.md), [`quest/m16/native-quic-relay.md`](/quest/m16/native-quic-relay.md) (pointing OOM-free collections to `kixel-ai/rattle#3`), [`quest/m12/README.md`](/quest/m12/README.md), and [`quest/README.md`](/quest/README.md).
   - Keep a short 2–3 line summary of the `stdlib32` and `mir2wasm` findings in [`docs/proving.md`](/docs/proving.md) / [`docs/mir2wasmgc.md`](/docs/mir2wasmgc.md) if any remaining link points there so no broken links remain.

2. **Remove stale `nix/rattle-root.nix` cache coupling & duplicate JS harnesses**
   - Remove `"nix/rattle-root.nix"` from [`quest.toml:23`](/quest.toml#L23) (`[repo].shell`), [`.github/workflows/armv7.yml:30`](/.github/workflows/armv7.yml#L30), and [`snek/src/tester/test.rs:466`](/snek/src/tester/test.rs#L466) so edits to the corpus-only `rattle-root` never invalidate the global dev-shell cache or trigger ARMv7 CI.
   - Delete duplicate [`parity/js/qmux.ts`](/parity/js/qmux.ts) (superseded by [`parity/js/cores.ts:234-259`](/parity/js/cores.ts#L234-L259)) and its `just qmux-js` wrapper if redundant; delete the hardcoded 7-kind `moq_wire` `"player"` MIR AST mutator (`arms.len() == 30`, indices `[0, 2, 8, 13, 14, 21, 26]`) from [`mir2wasmgc/examples/translate.rs:32-48,86-119`](/mir2wasmgc/examples/translate.rs#L32-L119).

3. **Verification (proven vs tested)**
   - **Proven:** nothing new (pure deletion).
   - **Tested only:** run `just docs`, `quest check`, and `nix develop --command quest gate just ci`, verifying zero broken links, zero orphaned workspace members, and green `mir2wasmgc` / `crates` / `tools` tests.

## Hosts

- linux - runs `just docs`, `quest check`, and `just ci`
