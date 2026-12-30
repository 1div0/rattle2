# [S] Queue interface types in mirtext::print::package for unread borrowed exports

## Goal

Keep every `.rpkg` bundle's `program` type definitions closed over all public types named in `interface.types` — including types that an exported function only borrows and never reads (such as `pub enum Bare1 { K0 }; pub fn f3(args: &Bare1) -> u64 { 4 }` or unread borrowed structs) — by queuing interface type IDs into [`rattle/mirtext/src/print.rt`](/rattle/mirtext/src/print.rt)'s `package` worklist after verifying that Rattle's `MirFile` retains their declarations.

Non-goals: synthesizing `TypeDefinition` metadata from `interface::Shape` inside [`rattle-lower/src/safe.rs`](/rattle-lower/src/safe.rs) (`Shape` lacks `repr.orders`, `discriminants`, `tag`, `valid`, and `align`, which would violate fail-closed layout rules), changing the hosted bootstrap format emitted by `print::items`, or widening unsupported borrowed-view ABI rules.

## Plan

Decided 2026-12-29 (`/quest-import` triage for [`#755`](https://github.com/kixel-ai/snek/issues/755)):
- ✅ Fix `.rpkg` `interface`/`program` closure at the producer in `rattle/mirtext` (after verifying Rattle's `MirFile` retains the `Declaration::Type` — fixing/tracking in `kixel-ai/rattle` first if pruned upstream) rather than synthesizing missing layout metadata in `rattle-lower/src/safe.rs` or keeping the API fuzzer workaround indefinitely (rejected: synthesizing `TypeDefinition` from `interface::Shape` violates fail-closed layout soundness; leaving `Maker::lent` filtered leaves valid unread-borrow public APIs broken).

Verified baseline on `main`:
- [`rattle/mirtext/src/interface.rt:96-101`](/rattle/mirtext/src/interface.rt#L96-L101) passes only function `roots` into `crate::print::package` ([`rattle/mirtext/src/print.rt:34-99`](/rattle/mirtext/src/print.rt#L34-L99)), whose worklist only queues types referenced by reached MIR `Term::Named(id, _)` ([`rattle/mirtext/src/print.rt:279-282`](/rattle/mirtext/src/print.rt#L279-L282)).
- Because MIR lowers `&Bare1` to `Ty::NonNull` when the body never reads through the reference, `interface.types` ([`interface.rt:119,532-605`](/rattle/mirtext/src/interface.rt#L532-L605)) records `Bare1` while `program` omits it, causing [`rattle-lower/src/safe.rs:344-350,1174-1182`](/rattle-lower/src/safe.rs#L344-L350) to fail closed (`"the type ... isn't in the input"`).
- Editing [`rattle/mirtext/src/print.rt`](/rattle/mirtext/src/print.rt) changes both the `mirtext` and `hosted_mir` source hashes in [`rattle/helpers.sh:4-15`](/rattle/helpers.sh#L4-L15) (see [the ARM64 bundle](/docs/proving.md#the-arm64-bundle) and [`snek.toml:25-39`](/snek.toml#L25-L39)); `print::package` is also called from [`rattle/mirtext/src/main.rt:75`](/rattle/mirtext/src/main.rt#L75).

Implementation steps:

1. **Verify `MirFile` retention first (gate against upstream pruning):**
   - Run a minimal reproducer containing both an unread borrowed ZST enum (`pub enum Bare1 { K0 }; pub fn f3(args: &Bare1) -> u64 { 4 }`) and an unread borrowed struct with fields (including nested `Option`/`Vec` fields) through `rattle verdict --mir`.
   - Inspect whether Rattle's `MirFile` `units` retains `Declaration::Type` for each borrowed type (note [`rattle/mirtext/src/private.rt:18-33`](/rattle/mirtext/src/private.rt#L18-L33) and [`rattle/mirtext/src/variance.rt:129-149`](/rattle/mirtext/src/variance.rt#L129-L149) already handle absent declarations).
   - If Rattle's compiler pruned `Declaration::Type` from `MirFile` `units` before `mirtext` runs, file and fix the root cause in `kixel-ai/rattle` first per [`AGENTS.md`](/AGENTS.md) rather than fabricating definitions in Rust.

2. **Seed `print::package`'s type worklist from `interface.types` ([`rattle/mirtext/src/interface.rt`](/rattle/mirtext/src/interface.rt), [`rattle/mirtext/src/print.rt`](/rattle/mirtext/src/print.rt), [`rattle/mirtext/src/main.rt`](/rattle/mirtext/src/main.rt)):**
   - Record each public type's `ItemId` (`ty.id()`) in `Reader::type_item` ([`rattle/mirtext/src/interface.rt:532-605`](/rattle/mirtext/src/interface.rt#L532-L605)) alongside `self.types`.
   - Pass those interface type IDs into `crate::print::package` ([`rattle/mirtext/src/print.rt:34-99`](/rattle/mirtext/src/print.rt#L34-L99); pass `&[]` from [`rattle/mirtext/src/main.rt:75`](/rattle/mirtext/src/main.rt#L75)) so `printer.types.add(id)` queues every interface type before `print`'s worklist loop runs — transitively printing each type's definition, nested field types, and referenced impls while leaving `print::items` / `print::slice` (the hosted bootstrap format) unchanged and leaving `rattle-lower/src/safe.rs` fail-closed if a type is still missing from `units`.

3. **Refresh helper bundles and affected MIR hashes:**
   - Coordinate timing with [`stand-ins-axioms-and-model-only-guards.md`](/quest/m12/stand-ins-axioms-and-model-only-guards.md) (PR `#752`), [`macos-arm64-proving.md`](/quest/m19/macos-arm64-proving.md) (PR `#747`), and [`release-snek-v0-3-0.md`](/quest/m19/release-snek-v0-3-0.md) so helper-bundle and MIR-hash churn stays batched cleanly.
   - Rebuild and pin the ARM64 helper bundles (`just packages` / `just stdlib-arm64` for `aarch64-linux` and `aarch64-darwin`, updating `snek.toml:25-39` if helper hashes change) and refresh every crate whose `.rpkg` gains newly emitted definitions via `just mir --upload`.

4. **Add regression fixtures and clean up the fuzzer filter:**
   - Add unread-borrowed fixtures covering ZST enums (`Bare1`), non-empty structs, and structs with nested `Option`/`Vec` fields across both `mir2rs` and `snek ffi` (plus negative refusal cases that must remain rejected, cross-checked against [`mir2rs-borrowed-value-views.md`](/quest/m9/mir2rs-borrowed-value-views.md)).
   - Once [`snek-ffi-differential-api-fuzzer.md`](/quest/m12/snek-ffi-differential-api-fuzzer.md) (PR `#753`) lands, remove the `Maker::lent` filter in `snek-ffi-fuzz/src/generate.rs` and replay seed 104 as a regression check.

5. **Verification (proven vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs for any refreshed crates (`just mir --upload`); `mirtext` itself is unproved host tooling.
   - **Tested only:** `mirtext` closure fixtures across `mir2rs`, `snek ffi`, `wasm32`, Miri (`just miri`), helper-bundle hash checks, and `just ci`.

## Closes

- [mirtext leaves out a type that an export only borrows and never reads](https://github.com/kixel-ai/snek/issues/755)

## Related

- [Build Tier-3 snek ffi differential API fuzzer across all 7 native languages and web](/quest/m12/snek-ffi-differential-api-fuzzer.md) - discovered `#755` on seed 104 and carries the temporary `Maker::lent` filter
- [Layout-match mir2rs enums and emit TRef<'a> views for Value structs](/quest/m9/mir2rs-borrowed-value-views.md) - sibling borrowed-reference surface rules
- [Release snek-v0.3.0 with macOS proving and universal LLVM backend fallback](/quest/m19/release-snek-v0-3-0.md) - coordinate ARM64 helper bundle rebuilds around the `v0.3.0` cut

## Hosts

- linux - proves/refreshes MIR, runs `mir2rs`/`snek ffi` fixtures, and rebuilds `aarch64-linux` helper bundles
- macos - rebuilds/verifies `aarch64-darwin` helper bundle when `rattle/mirtext/src/print.rt` changes
- x86_64
- aarch64
