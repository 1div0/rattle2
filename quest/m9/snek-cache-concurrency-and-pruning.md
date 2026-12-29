# [M] Eliminate snek cache lock storms, 20 GB thrashing, and 18k-file rescans

## Goal

Stop `~/.cache/snek` from serializing concurrent agents behind exclusive GC locks, wiping whole-tree `checked/` markers on unrelated evictions, re-scanning all 18k+ step receipts on every `prove --check`, and accumulating unpruned `rattle/` toolchains and remote rsync directories:

1. Raise the default cache budget from 20 GB to 100 GB and throttle automatic `tidy()` runs so multi-agent hosts stop thrashing at the eviction cliff (measured at 19.996 GB / 20.000 GB in `objects + unpacked + steps` and 1.99996 GB / 2.000 GB in `rs`).
2. Move `store::collect`'s full directory scans and receipt parsing outside the exclusive `opening` `flock`, holding `opening` only while capturing live leases/pins and performing removals, and cap cache-looker threads (`available_parallelism().min(16)`).
3. Replace `Tree::of`'s unconditional global `verify_steps()` scan with per-marker dependency lists so `checked/` hits validate only their own receipts/objects (preserving soundness on deletion or corruption) and unrelated evictions do not wipe other worktrees' `checked/` markers.
4. Prune stale `rattle/<old-commit>` toolchains and unlocked `rattle/remote/*` staging trees in `snek cache prune`.

Non-goals: weakening proof verification or trusting `checked/` markers across deleted/corrupted receipts or objects, changing `snek_runner`'s trust boundary or step cache keys, or changing lockless `work.*` directory reclamation (tracked separately in [`reclaim-lockless-work-dirs.md`](/quest/m9/reclaim-lockless-work-dirs.md)).

## Plan

1. **Raise default cache budget and throttle automatic `tidy()`:**
   - Raise `--cache-gb` / `SNEK_CACHE_GB` default from `20` to `100` in [`snek/src/main.rs:141-147`](/snek/src/main.rs#L141-L147) (raising the proportional `rs` share in [`snek/src/rs/cache.rs:19`](/snek/src/rs/cache.rs#L19) from 2 GB to 10 GB automatically).
   - In `tidy()` ([`snek/src/main.rs:1671-1679`](/snek/src/main.rs#L1671-L1679)), gate automatic `store::collect` behind a `.collect-stamp` cooldown (e.g., 1 hour, mirroring `FORGET_EVERY` in [`snek/src/tester/passes.rs:38`](/snek/src/tester/passes.rs#L38)) so concurrent runs do not trigger back-to-back collections after every single step write. Explicit `snek cache prune` ([`snek/src/cmd/cache.rs:27-49`](/snek/src/cmd/cache.rs#L27-L49)) bypasses the cooldown and runs immediately.

2. **Shrink the exclusive `opening` lock critical section in `store::collect` and cap looker threads:**
   - Today [`snek/src/store/collect.rs:88-107`](/snek/src/store/collect.rs#L88-L107) holds an exclusive `flock` on `~/.cache/snek/opening` while sequentially reading, SHA-256-verifying, and JSON-parsing all 18k+ files in `steps/` and `stat()`ing all 10k+ objects, blocking every concurrent agent's `Store::open`, `Store::find`, `Store::file`, `Store::pack`, `Store::runner`, and `Store::drop` ([`snek/src/store.rs`](/snek/src/store.rs)).
   - Split `collect()` into two phases:
     - **Phase 1 (unlocked):** scan `steps/`, `objects/`, `unpacked/`, `status/`, `runners/`, `hosted/`, `release/`, and `mir/`, tolerating `NotFound` races from concurrent runs and capturing candidate mtimes/sizes/references.
     - **Phase 2 (short exclusive `opening` lock):** read live leases and pins (`leases`, `pins`), sweep dead runs, re-run `choose` sparing anything pinned or newly created since Phase 1 (skipping entries whose mtime advanced past the Phase 1 snapshot), invalidate affected `checked/` markers, and unlink only the chosen removals.
   - Cap cache-looker thread pools in [`snek/src/drive.rs:112`](/snek/src/drive.rs#L112) and [`snek/src/runner.rs:707`](/snek/src/runner.rs#L707) to `available_parallelism().min(16)` instead of spawning 128 threads per process contending on `opening`.

3. **Sound per-marker `checked/` verification instead of global `verify_steps()`:**
   - Today [`snek/src/checked.rs:43`](/snek/src/checked.rs#L43) runs `host.store.verify_steps()?` ([`snek/src/store.rs:133-147`](/snek/src/store.rs#L133-L147)) on every `Tree::of` call (twice on a miss at [`snek/src/cmd/prove.rs:58`](/snek/src/cmd/prove.rs#L58) and [`snek/src/cmd/prove.rs:118`](/snek/src/cmd/prove.rs#L118)), reading + parsing every receipt in the global store even for unrelated commits/branches, and [`snek/src/store/collect.rs:178-189`](/snek/src/store/collect.rs#L178-L189) wipes every file in `checked/` on any single eviction.
   - Store a versioned JSON payload in each `checked/<key>` marker containing `{ "said": ..., "steps": [...], "objects": [...] }` (the sorted step keys and object digests that the passing `prove --check` actually relied on).
   - Remove the unconditional global `verify_steps()` call from `Tree::of`. On a `checked/` hit (`Tree::said`), verify in parallel (bounded to `min(cpus, 16)`) that every recorded step receipt still exists and parses with its sealed hash and every recorded object file is still present (`is_file()`); treat any missing/damaged entry or legacy unversioned marker as a miss (falling through to a normal `prove --check`).
   - In `store::collect`, delete only `checked/` markers that are unparseable/legacy or whose recorded `steps`/`objects` intersect `gone.entries`/`gone.objects`, leaving other worktrees' valid markers intact.

4. **Prune stale `rattle/` toolchains and `rattle/remote/*` trees:**
   - Extend `store::collect` to age-evict directories in `~/.cache/snek/rattle/<commit>` (excluding the currently active pin if pinned in a live lease, or older than `limits.age`) and `~/.cache/snek/rattle/remote/*` (only after `try_lock()` succeeds on the sibling `.lock` file from [`rattle/on.sh:10-16`](/rattle/on.sh#L10-L16) and mtime exceeds `limits.age`), counting freed bytes in `Collected`.

5. **Verification (proven vs tested):**
   - **Proven:** None (host Rust tooling in `snek` only; no Rattle MIR changes).
   - **Tested only:** Add unit tests in `snek/src/store/collect/test.rs` and `snek/src/checked/test.rs` covering: (a) throttled `tidy()` vs immediate `snek cache prune`, (b) concurrent `Store::find` / `Store::pack` not blocked during Phase 1 scan and newly pinned entries spared in Phase 2, (c) `checked/` marker hit failing closed when any recorded step receipt is corrupted/deleted or any recorded object is missing while sparing unrelated worktree markers during eviction, and (d) age-pruning of unlocked `rattle/remote/*` and stale `rattle/<commit>` directories while sparing locked ones. Run `cargo test -p snek` and `just ci`.

## Related

- [Reclaim lockless work directories in snek](/quest/m9/reclaim-lockless-work-dirs.md) - sibling `~/.cache/snek/work` cleanup touching `snek/src/sandbox.rs`
- [Add configurable SNEK_JOBS concurrency cap and hard-link proof staging](/quest/m9/snek-concurrency-governor-and-hardlink-staging.md) - companion multi-agent concurrency improvements in `snek`
