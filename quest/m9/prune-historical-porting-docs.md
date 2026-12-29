# [S] Prune historical porting diaries, dropped-backend docs, and stale counts

## Goal

Delete obsolete historical porting plans and dropped-backend documentation ([`rattle/PORTING.md`](/rattle/PORTING.md), [`rattle/KUIC_PORTING.md`](/rattle/KUIC_PORTING.md), [`rattle/AUTH_PORTING.md`](/rattle/AUTH_PORTING.md), [`docs/mir2js.md`](/docs/mir2js.md), and [`docs/rust2.md`](/docs/rust2.md) if still present after `delete-rust2`), update all inbound links, and fix verified stale factual counts across [`docs/`](/docs/testing.md) so agents read only live, accurate documentation.

Non-goals: deleting active crate `README.md` files (owned by each crate's graduation/retirement quest), removing `docs/catalog.md` provenance rows for still-in-tree crates, or rewriting [`rattle/GUIDE.md`](/rattle/GUIDE.md)'s live Rattle idioms.

## Plan

Decided 2026-12-29 (maintainer, `/quest-plan` vision/agents audit):
- ✅ Delete obsolete historical porting diaries (`rattle/PORTING.md`, `rattle/KUIC_PORTING.md`, `rattle/AUTH_PORTING.md`) and dropped-backend post-mortems (`docs/mir2js.md`, plus `docs/rust2.md` once `delete-rust2` lands) rather than carrying dead docs in-tree, preserving any still-relevant lessons concisely in git history or [`rattle/GUIDE.md`](/rattle/GUIDE.md) (rejected: keeping historical porting diaries linked from `rattle/GUIDE.md` and `README.md`).

Verified baseline on `main`:
- [`rattle/PORTING.md`](/rattle/PORTING.md) (315 lines), [`rattle/KUIC_PORTING.md`](/rattle/KUIC_PORTING.md) (236 lines), and [`rattle/AUTH_PORTING.md`](/rattle/AUTH_PORTING.md) (217 lines) are superseded trial logs linked from [`rattle/GUIDE.md`](/rattle/GUIDE.md) line 3 and [`quest/README.md`](/quest/README.md).
- [`docs/mir2js.md`](/docs/mir2js.md) describes a deleted backend (`mir2js`) that has been gone through two backend generations (WasmGC -> `mir2llvm -> wasm32`) and still appears in the root `README.md` Topics index.
- [`docs/testing.md`](/docs/testing.md) line 10 claims `calls` is enabled *"for 16 crates so far"*, whereas only 13 `[rs]` crates currently configure `calls` in `snek.toml`.

Implementation steps:

1. **Audit inbound links and migrate any single live fact:**
   - Run `git grep` for `PORTING.md`, `KUIC_PORTING.md`, `AUTH_PORTING.md`, and `mir2js.md` across `docs/`, `rattle/`, `quest/`, `README.md`, and `site/`.
   - Confirm no live technical rule exists only in those files (fold any unique non-duplicated Rattle porting pitfall into [`rattle/GUIDE.md`](/rattle/GUIDE.md) in 1–2 lines if needed).
2. **Delete dead docs and clean up links & stale counts:**
   - Remove `rattle/PORTING.md`, `rattle/KUIC_PORTING.md`, `rattle/AUTH_PORTING.md`, and `docs/mir2js.md` (and `docs/rust2.md` if `rust2` removal has already landed and no live test references it).
   - Repoint or remove links in [`rattle/GUIDE.md`](/rattle/GUIDE.md), [`quest/README.md`](/quest/README.md), [`quest/m16/README.md`](/quest/m16/README.md), [`docs/mir2llvm.md`](/docs/mir2llvm.md), and `rattle/*/README.md`.
   - Fix verified stale counts in [`docs/testing.md`](/docs/testing.md) (including line 10's `calls` crate count) and audit [`docs/development.md`](/docs/development.md) / [`docs/proving.md`](/docs/proving.md) for any references to deleted targets or recipes.
   - Regenerate `README.md` index and `docs/catalog.md` via `just docs`.
3. **Verification (proven vs tested):**
   - **Proven:** No Rattle sources or MIR change.
   - **Tested only:** Run `python3 docs/catalog.py --check`, `python3 docs/catalog_test.py`, `quest check`, and `just ci`.

## Related

- [Remove rust2, and say what it still holds](/quest/m14/delete-rust2.md) - removes `rust2` build inputs and updates `docs/rust2.md`

## Hosts

- linux - runs `just docs`, `quest check`, and `just ci`
