# [M] Wrap and verify MoQ's proven cores for the web

## Goal

Finish the caller-facing comparison with `moq/js` before graduating `moq_auth` and retiring `rust2`. Publishing npm packages and replacing packages in `moq-dev/moq` remain outside this quest.

## Plan

[PR #454](https://github.com/kixel-ai/rattle2/pull/454) records the [nine-core baseline](/README.md#straight-to-webassembly-gc), including whole-script route and track traces, direct timings for four operations and the seven-kind player experiment. [Subtype-enum lowering](/quest/m14/wasmgc-subtype-enums.md) owns the next size measurement for [#173](https://github.com/kixel-ai/rattle2/issues/173).

- Compare the caller-facing `moq_auth` schemas used by `js/auth` with the Rust wrapper, covering accepted inputs, refusals and conversions. The existing `Claims`, `Scope` and `Grant` vectors provide 747 validation calls and the report names each known semantic difference.
- Extend [the paired harness](/parity/js/compare.ts) to the remaining comparable operations for `moq_wire`, `moq_mux_core` and `qmux`, and keep the existing route and track trace checks in the same Node, Bun and Chromium run. The report records that `slab`, `moq_json` and `moq_msf` have no caller-facing `moq/js` operation with the same contract, while their application parity remains covered by the web package tests.
- Update the [report](/README.md#straight-to-webassembly-gc) with the direct comparisons and remaining gaps. Rattle proves only its MIR contracts. The web backend, runtime and engines are tested.

**Decisions**

- Decided 2026-12-26 (maintainer, /quest-run): ✅ `mir2wasmgc` for the web, with payloads in its linear memory, as long as none is copied only to lend it (rejected: [TypeScript](/README.md#straight-to-typescript), at twice the size and 17 times the time or more on the cores). [The benchmark on real web APIs](/README.md#through-streams-and-webcodecs) has it within 3% of that to receive in Chromium, and faster on the rest. Bun takes 0.12 µs more for a received frame of audio.
- Decided 2026-12-25: ✅ pause web-wrapper/parity completion behind [the `mir2wasmgc` spike](/README.md#straight-to-webassembly-gc) and the maintainer web-backend pick, keep [#173](https://github.com/kixel-ai/rattle2/issues/173) open until measured on the chosen backend, and rescope this quest from `[L]` to `[M]` covering the picked backend's caller-facing `Api`/`.d.ts` wrapper plus remaining parity/reporting (rejected: closing `#173` before measuring; blocking web graduation on the native addon chain).

## Related

- [Node and React Native](/quest/m13/ffi-node-and-react-native.md) - shares the `snek-ffi` `.d.ts` generator contract
- [moq_wire: one read and write for all messages can't be tree-shaken](https://github.com/kixel-ai/rattle2/issues/173) - measure on the chosen web backend before splitting `moq_wire::read`

## Hosts

- linux - from committed or fetched MIR, so `azure-arm`, `fedora` or `desktop`
- macos - `mini`, for the same checks
