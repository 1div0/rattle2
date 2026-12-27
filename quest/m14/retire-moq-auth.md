# [S] Retire moq_auth shadow port after moq graduation

## Goal

Once `moq-dev/moq` owns `moq_auth` (and its `moq`-owned foundations `kio`, `paths`, `kixel_net`) as native Rattle for `rs/moq-auth` ([moq-dev/moq#13783](https://github.com/moq-dev/moq/issues/13783)), delete `rattle/moq_auth`, `generated/moq_auth`, `parity/auth`, and `moq_auth`'s drift pin from `rattle2` (and repoint remaining `rattle2` crates and `ffi` cleanly to `moq-dev/moq`'s canonical Rattle crates via pinned external Git dependencies). `js/auth` is decoupled and follows once [Spike `mir2llvm -> wasm32` to replace `mir2wasmgc`](/quest/m14/mir2llvm-wasm32-spike.md) settles the web backend.

## Plan

Decided 2026-12-27 (maintainer, `/quest-plan`):
- ✅ Split [`moq-dev/moq#13783`](https://github.com/moq-dev/moq/issues/13783#issuecomment-8126317129) so `rs/moq-auth` (Rust-only via `snek rs`) graduates immediately once `snek-v0.2.0` and `kodecs#539` land, without waiting on `js/auth` or `mir2wasmgc` (rejected: keeping `rs/moq-auth` coupled to `js/auth` on `mir2wasmgc`).

Decided 2026-12-25:
- ✅ Graduate `moq_auth` second (Vertical Slice #2, after `kodecs_h265` proves the Rust + `crates.io` workflow) (rejected: starting with `moq_auth` first; keeping `rust2-wasm` for `js/auth`).
- ✅ Delete `parity/auth`, `[oracle.files]`, and `moq_auth`'s drift pin in the same graduation cutover after migrating unique regression vectors into permanent `moq-auth` tests (rejected: keeping a frozen historical oracle for one release cycle).

Steps once the `rs/moq-auth` half of [moq-dev/moq#13783](https://github.com/moq-dev/moq/issues/13783) lands on `moq-dev/moq` `main` (and [`mir2llvm-wasm32-spike.md`](/quest/m14/mir2llvm-wasm32-spike.md) has measured `moq_auth`):

- Verify all unique regression vectors from [`parity/auth`](/parity/auth) are covered by `moq-dev/moq`'s permanent Rust auth tests, and migrate or preserve any JS-only vectors/fixtures (`parity/auth` / `just ffi-js` / `parity/js/compare.ts`) in `moq-dev/moq` (or keep a minimal JS-only fixture and update [`just/ffi.just`](/just/ffi.just) so `just ffi-js` never breaks on deleted `parity/auth` before `js/auth` lands).
- Add pinned `[external.*]` entries in root [`snek.toml`](/snek.toml) pointing at the landed `moq-dev/moq` commit SHA for any moved foundation crates (`kio`, `paths`, `kixel_net`) still depended on by ungraduated `rattle2` crates (`moq_wire`, `moq_route`, `moq_session`, `kongest`, etc.), and delete their duplicate `rattle/` copies here so one canonical copy exists. (`record` is bundled inside `snek` by standalone `snek`, so neither `moq` nor `rattle2` duplicates it or depends back on `rattle2`.)
- Delete `rattle/moq_auth`, `generated/moq_auth`, `parity/auth` (once JS vectors/references in `just/ffi.just` are migrated or decoupled), and `[upstream.moq.pins].auth` from [`snek.toml`](/snek.toml) (plus `rattle/moq_auth/src/{cases,leases}.rt` from [`nix/fmt.nix`](/nix/fmt.nix#L8-L9) and [`quest.toml`](/quest.toml#L106)).
- Update [`quest.toml`](/quest.toml), [`Cargo.toml`](/Cargo.toml), [`ffi/`](/ffi) (retiring duplicate `ffi` scaffolding once `moq` owns it), and [`README.md`](/README.md).
- Re-prove affected crates, upload updated MIR to `mir.moq.dev`, and verify `just ci` passes and `just drift` no longer lists `moq_auth` (frozen ungraduated ports may still report upstream drift).

## Waiting

- moq-dev/moq: `rs/moq-auth` (plus `kio`, `paths`, `kixel_net`) lands on `moq-dev/moq` `main` per [moq-dev/moq#13783](https://github.com/moq-dev/moq/issues/13783#issuecomment-8126317129) (`js/auth` decoupled behind the `mir2llvm -> wasm32` spike). Check `moq-dev/moq` `main` for native-Rattle `rs/moq-auth` and migrated `parity/auth` vectors.

## Required

- [Spike mir2llvm to wasm32 to replace mir2wasmgc](/quest/m14/mir2llvm-wasm32-spike.md) - measures `moq_auth` on `mir2llvm -> wasm32` vs `mir2wasmgc` before `rattle/moq_auth` and `parity/auth` are deleted

## Related

- [Retire kodecs_h265 and rbsp shadow ports after kodecs graduation](/quest/m9/graduate/retire-kodecs-h265.md) - Vertical Slice #1 preceding `moq_auth`

## Hosts

- linux - re-proving remaining dependents of moved foundation crates requires x86-64 Linux
- x86_64
