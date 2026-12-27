# [S] Retire moq_json shadow port after moq graduation

## Goal

Once `moq-dev/moq` owns `moq_json` (plus `moq_json_doc`, `moq_json_patch`, `moq_json_window`) as native Rattle for `rs/moq-json` (re-filed after `moq-dev/moq#14293` closed `NOT_PLANNED`; `js/json` decoupled behind [`mir2llvm-wasm32-spike.md`](/quest/m14/mir2llvm-wasm32-spike.md)), delete `rattle/moq_json*`, `generated/moq_json`, `json/`, `parity/json`, and `moq_json`'s drift pin from `rattle2`.

## Plan

Steps once native-Rattle `rs/moq-json` lands on `moq-dev/moq` `main`:

- Verify unique regression vectors from [`parity/json`](/parity/json) are covered by `moq-dev/moq`'s permanent Rust JSON tests.
- Delete `rattle/moq_json`, `rattle/moq_json_doc`, `rattle/moq_json_patch`, `rattle/moq_json_window`, `generated/moq_json`, `json/`, `parity/json`, and `[upstream.moq.pins].json` from [`snek.toml`](/snek.toml). No remaining `rattle2` crate depends on `moq_json*`, so no new `[external.*]` entry is needed (if any `moq-dev/moq` `[external.*]` pin in root `snek.toml` is updated, advance all `moq-dev/moq` pins together to one shared landed commit SHA).
- Remove the `json-js` recipe from [`just/parity.just`](/just/parity.just), update [`Cargo.toml`](/Cargo.toml), [`quest.toml`](/quest.toml), `mir2wasmgc` tests, and [`README.md`](/README.md), then verify `just ci` and `just drift` pass.

## Waiting

- moq-dev/moq: native-Rattle `rs/moq-json` graduation (re-filed after closed-`NOT_PLANNED` [moq-dev/moq#14293](https://github.com/moq-dev/moq/issues/14293)) lands on `moq-dev/moq` `main`. Check `moq-dev/moq` `main` for native-Rattle `rs/moq-json` and migrated `parity/json` vectors.

## Hosts

- linux - from fetched MIR, or `x86_64` Linux if dependent proofs rerun
