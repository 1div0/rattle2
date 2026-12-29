# [M] Decouple non-semantic host pins and interpreter inputs from mir/sources.sha256

## Goal

Eliminate repo-wide ~170-file `mir/sources.sha256` and `mir/rpkg.sha256` churn storms whenever a new proving host is added/refreshed in `[rattle.hosts]` of root [`snek.toml`](/snek.toml) or when [`rattle/interpret`](/rattle/interpret) changes for crates that have no interpreted cases — without weakening proof freshness or cross-host `sources.sha256` byte-identity:

1. **Attest `[rattle].commit` plus a host-independent proof-relevant stdlib-content digest rather than every platform's `[rattle.hosts.*]` tarball in per-crate `sources.sha256`:** replace the `[rattle.hosts]` loop in `settings()` in [`snek/src/repo.rs`](/snek/src/repo.rs) with `rattle.commit` plus a host-independent digest of what defines the proven standard library and logic (e.g., `snek::manifest::LIBRARY` and the proof-relevant stdlib/logic definitions in `rattle/steps.py`, excluding host-specific bundles and developer-only formatting binaries like `rattle_format`/`antt`). Adding or rebuilding a platform bundle (`aarch64-darwin`, `aarch64-linux`, `x86_64-linux`) or bundling non-proving helper tools no longer invalidates every committed crate in git when `[rattle].commit` and the proven stdlib contents are unchanged, while same-commit stdlib content changes (such as [`/quest/m19/expose-stdlib-arena.md`](/quest/m19/expose-stdlib-arena.md) adding `arena` in `rattle/steps.py`) still invalidate stale committed MIR cleanly across all hosts. Keep exact per-host `(compiler, stdlib)` hash verification enforced by `snek toolchain`, `snek prove`, and `snek_runner` against root `snek.toml`.
2. **Scope `rattle/interpret` and `SNEK_INTERPRET_DIGEST` strictly to crates with interpreted/shown cases:** only include `SNEK_INTERPRET_DIGEST` and `rattle/interpret/**` in a crate's `sources.sha256` when `wanted(manifest, folder)` has non-empty `interpreted` or `shown` items (or when `cases.txt` is produced), so edits to `rattle/interpret` never churn crates that don't run the interpreter.
3. **Preserve byte-identical cross-host `sources.sha256` and fail-closed freshness:** ensure `x86_64-linux`, `aarch64-linux`, and `aarch64-darwin` still write identical `mir/sources.sha256` and `mir/rpkg.sha256` files, and update every affected freshness/external-repo test and [`docs/proving.md`](/docs/proving.md).

Non-goals: weakening `snek toolchain` or `snek_runner` verification of the active host's pinned `(compiler, stdlib)` hashes in root `snek.toml`, decoupling `ForTests.antt` (owned by [`/quest/m9/isolate-for-tests-proofs.md`](/quest/m9/isolate-for-tests-proofs.md)), or changing `rpkg.json`'s schema (owned by [`/quest/m12/rpkg-v2-interface-and-mir2rs-soundness.md`](/quest/m12/rpkg-v2-interface-and-mir2rs-soundness.md)).

## Plan

Decided 2026-12-29 (maintainer, `/quest-plan` 24h PR audit — superseding the 2026-12-26 `m19` decision in [`quest/m19/README.md`](/quest/m19/README.md)):
- ✅ Scope `rattle/interpret` / `SNEK_INTERPRET_DIGEST` to crates with interpreted/shown cases AND attest `[rattle].commit` plus a host-independent stdlib-content digest (rather than every platform's `[rattle.hosts.*]` compiler/stdlib hashes) in per-crate `mir/sources.sha256` so adding a host or refreshing an unrelated host's bundle stops rewriting ~170 `mir/` files per PR (as happened four times in 24h across PRs [#580](https://github.com/kixel-ai/snek/pull/580), [#586](https://github.com/kixel-ai/snek/pull/586), [#684](https://github.com/kixel-ai/snek/pull/684), and [#587](https://github.com/kixel-ai/snek/pull/587) with byte-identical `rpkg.json`/`calls.txt`/`cases.txt`), while same-commit stdlib content changes (like `rattle/steps.py` adding `arena`) still invalidate `sources.sha256` and exact per-host `(compiler, stdlib)` digests remain enforced at runtime by `snek toolchain` / `snek_runner` / `snek prove` against root `snek.toml` (rejected: scoping only `interpret` while keeping all `[rattle.hosts]` in every crate; attesting `[rattle].commit` alone without stdlib-content inputs; keeping the current format and accepting 170-file churn on every host/tool update).

Implementation steps:

1. **Decouple `[rattle.hosts]` from per-crate `settings()` while attesting host-independent stdlib build inputs ([`snek/src/repo.rs`](/snek/src/repo.rs), [`snek/build.rs`](/snek/build.rs)):**
   - In `settings(manifest, chain, folder)` (`snek/src/repo.rs:830-849`), replace the loop hashing `rattle.hosts` `(host, compiler, stdlib)` with `rattle.commit` plus a host-independent stdlib-content digest (covering the bundled [`rattle/steps.py`](/rattle/steps.py) stdlib/logic definitions and `snek::manifest::LIBRARY`, baked at build time alongside `SNEK_PRINT_DIGEST` or read from the bundled `steps.py` so external repositories without `rattle/steps.py` compute the exact same digest across hosts).
   - Verify that step cache keys in [`snek/src/plan.rs`](/snek/src/plan.rs), [`snek/src/checked.rs`](/snek/src/checked.rs), and [`rattle/snek_runner`](/rattle/snek_runner) STILL hash the active host's exact `compiler` and `stdlib` digests so rebuilding a host bundle always re-runs proof steps locally while leaving committed `mir/sources.sha256` untouched when the produced MIR and stdlib contents are unchanged.

2. **Scope interpreter inputs to crates that run the interpreter ([`snek/src/repo.rs`](/snek/src/repo.rs), [`snek/src/bundle.rs`](/snek/src/bundle.rs)):**
   - Split `bundle::PRINTING` (or filter `owned.get(&None)` in `Sources::lines`) into printing tools (`mirtext`, `corpus/join`, `SNEK_PRINT_DIGEST`) vs. interpreter tools (`interpret`, `SNEK_INTERPRET_DIGEST`).
   - Include `SNEK_INTERPRET_DIGEST` and `rattle/interpret/**` in `Sources::of` only when `wanted(manifest, folder)` has `!it.interpreted.is_empty() || !it.shown.is_empty()` (matching when `snek prove` actually produces `cases.txt` or runs the interpreter).

3. **Refresh committed `mir/` once, update docs, and coordinate downstream repos:**
   - Run `just mir --upload` once in this PR to migrate committed `mir/sources.sha256` and `mir/rpkg.sha256` to the decoupled format.
   - Update [`snek.toml`](/snek.toml) comments, [`docs/proving.md`](/docs/proving.md), and unit/integration tests in [`snek/src/repo/test.rs`](/snek/src/repo/test.rs), [`snek/src/affected/test.rs`](/snek/src/affected/test.rs), and [`snek/tests/standalone.sh`](/snek/tests/standalone.sh) proving that:
     - Adding or changing an unrelated `[rattle.hosts.<other>]` entry leaves `sources.sha256` unchanged while changing `[rattle].commit` or the host-independent stdlib-content definition (`rattle/steps.py` / `LIBRARY`) invalidates every crate.
     - Changing `rattle/interpret` invalidates crates with `interpreted`/`shown` entries and leaves crates without them untouched.
     - Changing the active host's `stdlib` still invalidates local proof step cache keys (`checked::Tree` and step keys).
   - Because this changes the `sources.sha256` line set, file follow-up refresh issues in downstream pinned repos (`moq-dev/moq`, `moq-dev/kodecs`, `moq-dev/metrics`) when landing per [`AGENTS.md`](/AGENTS.md).

4. **Verification (proven vs tested):**
   - **Proven:** All in-repo Rattle crates remain proven by pinned Rattle (with byte-identical `rpkg.json`, `calls.txt`, and `cases.txt`).
   - **Tested only:** `snek` `repo`/`affected`/`checked` tests, `snek/tests/standalone.sh`, and `just ci`.

## Related

- [Expose Rattle's library/arena as an always-available stdlib crate](/quest/m19/expose-stdlib-arena.md) - adds `arena` to `rattle/steps.py` without bumping `[rattle].commit`, relying on the host-independent stdlib-content digest to invalidate `sources.sha256`
- [Add snek fmt wrapping Rattle's tools/format and antt fmt](/quest/m9/snek-fmt-rattle-and-antt.md) - bundles non-proving formatter binaries in `stdlib` without needing to churn ~170 unrelated `mir/sources.sha256` files once this quest lands
- [Enforce fail-closed MIR freshness, sibling hashes, and materialized-source integrity](/quest/m12/fail-closed-mir-freshness-and-materialization.md) - touches `sources.sha256` freshness checks (coordinate if PR `#691` is in flight)
- [Isolate ForTests.antt from production proofs and mir/sources.sha256](/quest/m9/isolate-for-tests-proofs.md) - also edits `snek/src/repo.rs` `Sources::lines` (coordinate if PR `#696` is in flight)

## Hosts

- linux - runs `just mir --upload`, `snek` unit/standalone tests, and `just ci`
