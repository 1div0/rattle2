# [S] Reclaim lockless work directories in snek

## Goal

Make `snek`'s work-directory lifecycle in [`snek/src/sandbox.rs`](/snek/src/sandbox.rs) reclaim stale `work.*` directories even when `.lock` is missing, prevent `Work::drop` from deleting `.lock` before directory removal succeeds or silently swallowing removal failures, and coordinate safely with older `snek` binaries sharing `~/.cache/rattle2/snek`.

Non-goals: changing `snek/src/store.rs` run-lease locking or adding `bwrap`/OS mount namespaces.

## Plan

Decided 2026-12-28 (triage, `/quest-import`):
- ✅ Mirror `Store::open`'s `.gate` + sibling `.lock` pattern and add a conservative grace-period sweep for lockless `work.*` directories (rejected: keeping an interior `.lock` inside `work.*`, which `remove_dir_all` can delete before the rest of the directory; sweeping lockless `work.*` directories immediately without a grace period, which races older `snek` binaries sharing `~/.cache/rattle2/snek` without `.gate`).

1. **Coordinate with `.gate` and move `.lock` beside `work.*`**
   - Mirror `Store::open` ([`snek/src/store.rs:148-167`](/snek/src/store.rs#L148-L167), [`snek/src/store.rs:622-660`](/snek/src/store.rs#L622-L660)): serialize work-directory staging (`Sealed::stage`, [`snek/src/sandbox.rs:262-291`](/snek/src/sandbox.rs#L262-L291)) and sweeping (`sweep_stale`, [`snek/src/sandbox.rs:228-249`](/snek/src/sandbox.rs#L228-L249)) with a `.gate` lock in `work_root`.
   - Open draft PR [`#580`](https://github.com/kixel-ai/rattle2/pull/580) (`quest/m9/snek-staged-runner-hardening`) also introduces `.gate` in `snek/src/sandbox.rs` — match the `.gate` filename and coordinate with `#580` if still open when implementing.
   - Place each work directory's lock **beside** it (`work.<pid>.<rand>.lock` next to `work.<pid>.<rand>`), acquired and locked before releasing `.gate`.

2. **Explicit removal and delete-lock-last in `Work::drop`**
   - Replace `Work`'s reliance on `TempDir::drop` ([`snek/src/sandbox.rs:251-260`](/snek/src/sandbox.rs#L251-L260)), which silently discards removal errors after an interior `.lock` may already have been deleted.
   - In `Work::drop`, thaw and explicitly `fs::remove_dir_all` the work directory, report any non-`NotFound` removal error (`eprintln!`), and only close and unlink the sibling `.lock` after directory removal succeeds (dropping the `File` handle before unlinking for Windows compatibility).
   - If directory removal fails, leave the sibling `.lock` intact so the next `sweep_stale` reclaims it.

3. **Reclaim legacy and lockless `work.*` directories safely in `sweep_stale`**
   - Hold `.gate` across `sweep_stale` ([`snek/src/sandbox.rs:228-249`](/snek/src/sandbox.rs#L228-L249)).
   - If a sibling `work.<pid>.<rand>.lock` (or legacy interior `.lock` from older `snek` binaries) exists: `try_lock`, drop the `File` handle (for Windows compatibility), thaw and `fs::remove_dir_all` the directory, then unlink the sibling lock file. Also unlink orphaned `work.*.lock` files whose directory is already gone once `try_lock` succeeds.
   - If **no** lock file exists at all: sweep the directory only once its mtime exceeds a conservative grace period (e.g., 1 hour, parameterized for tests) so older `snek` binaries sharing `~/.cache/rattle2/snek` without `.gate` cannot be raced mid-stage.

4. **Tests, cache digest, and platform notes**
   - Add unit tests in [`snek/src/sandbox/test.rs`](/snek/src/sandbox/test.rs) (updating the existing `sweep_stale` assertions at [`snek/src/sandbox/test.rs:88-93`](/snek/src/sandbox/test.rs#L88-L93) and [`snek/src/sandbox/test.rs:149-152`](/snek/src/sandbox/test.rs#L149-L152) to account for `.gate` and sibling `.lock` files) covering:
     - lockless `work.*` directory with contents swept once past the grace period,
     - fresh lockless `work.*` directory spared within the grace period,
     - actively staged/locked `work.*` directory spared,
     - sibling `.lock` deleted only after directory removal succeeds (and preserved if removal fails).
   - `snek/src/sandbox.rs` hashes into `SNEK_SANDBOX_DIGEST` ([`snek/build.rs:78-88`](/snek/build.rs#L78-L88)), so editing it invalidates cached sandbox step keys.
   - Keep Windows handle-close ordering clean (close lock `File` handles before unlinking or removing directories) even when developed and tested on Linux.

5. **Verification (proven vs tested)**
   - **Proven:** None (host Rust tooling in `snek` only; no Rattle MIR changes).
   - **Tested only:** `cargo test -p snek` (covering the new `sandbox::test` cases) and `just ci`.

## Closes

- [snek: sweep_stale never reclaims work directories without a .lock](https://github.com/kixel-ai/rattle2/issues/610)

## Related

- [PR #580](https://github.com/kixel-ai/rattle2/pull/580) (`quest/m9/snek-staged-runner-hardening`) — also introduces `.gate` in `snek/src/sandbox.rs`
- [Issue #609](https://github.com/kixel-ai/rattle2/issues/609) — one source of leftover `work.*` directories containing `home`
