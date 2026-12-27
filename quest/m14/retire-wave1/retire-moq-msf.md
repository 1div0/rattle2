# [S] Retire moq_msf shadow port after moq graduation

## Goal

Once `moq-dev/moq` owns `moq_msf` as native Rattle for `rs/moq-msf` (re-filed after `moq-dev/moq#14292` closed `NOT_PLANNED`; `js/msf` decoupled behind [`mir2llvm-wasm32-spike.md`](/quest/m14/mir2llvm-wasm32-spike.md)), delete `rattle/moq_msf`, `generated/moq_msf`, `parity/msf`, and `moq_msf`'s drift pin from `rattle2`.

## Plan

Steps once native-Rattle `rs/moq-msf` lands on `moq-dev/moq` `main`:

- Verify unique regression vectors from [`parity/msf`](/parity/msf) are covered by `moq-dev/moq`'s permanent Rust MSF tests.
- Delete `rattle/moq_msf`, `generated/moq_msf`, `parity/msf`, and `[upstream.moq.pins].msf` from [`snek.toml`](/snek.toml). No remaining `rattle2` crate depends on `moq_msf`, so no new `[external.*]` entry is needed (if any `moq-dev/moq` `[external.*]` pin in root `snek.toml` is updated, advance all `moq-dev/moq` pins together to one shared landed commit SHA).
- Remove the `msf-js` recipe from [`just/parity.just`](/just/parity.just), update [`Cargo.toml`](/Cargo.toml), [`quest.toml`](/quest.toml), `mir2wasmgc` tests, and [`README.md`](/README.md), then verify `just ci` and `just drift` pass.

## Waiting

- moq-dev/moq: native-Rattle `rs/moq-msf` graduation (re-filed after closed-`NOT_PLANNED` [moq-dev/moq#14292](https://github.com/moq-dev/moq/issues/14292)) lands on `moq-dev/moq` `main`. Check `moq-dev/moq` `main` for native-Rattle `rs/moq-msf` and migrated `parity/msf` vectors.

## Hosts

- linux - from fetched MIR, or `x86_64` Linux if dependent proofs rerun
