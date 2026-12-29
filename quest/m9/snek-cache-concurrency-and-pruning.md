# [M] Eliminate snek cache lock storms, checked-cache thrashing, and 18k-file rescans

## Goal

Stop `~/.cache/snek` from serializing concurrent agents behind exclusive GC locks, wiping whole-tree `checked/` markers on unrelated evictions, re-scanning all 18k+ step receipts on every `prove --check`, and accumulating unpruned `rattle/` toolchains and remote rsync directories:

1. Throttle automatic `tidy()` runs behind a cooldown stamp so multi-agent hosts running near their cache limit (measured at 19.996 GB / 20.000 GB in `objects + unpacked + steps` and 1.99996 GB / 2.000 GB in `rs`) stop firing back-to-back GC passes after every single step write, while keeping the universal `--cache-gb 20` default intact for laptops/CI runners and documenting `SNEK_CACHE_GB` for shared multi-agent hosts.
2. Move `store::collect`'s full directory scans and receipt parsing outside the exclusive `opening` `flock`, holding `opening` only while capturing live leases/pins and performing removals, and cap cache-looker threads (`available_parallelism().min(16)`).
3. Replace `Tree::of`'s unconditional global `verify_steps()` scan with per-marker dependency lists so `checked/` hits validate only their own receipts/objects (preserving soundness on deletion or corruption) and unrelated evictions do not wipe other worktrees' `checked/` markers.
4. Safely age-prune stale `rattle/<old-commit>` toolchains and unlocked `rattle/remote/*` staging trees in `snek cache prune` using explicit last-used stamps, digest pins, directory thawing, and symlink guards.

Non-goals: weakening proof verification or trusting `checked/` markers across deleted/corrupted receipts or objects, changing `snek_runner`'s trust boundary or step cache keys, or changing lockless `work.*` directory reclamation (already landed in PR #636).

## Plan

1. **Throttle automatic `tidy()` while keeping the `--cache-gb 20` default:**
   - Keep `--cache-gb` / `SNEK_CACHE_GB` default at `20` in [`snek/src/main.rs:141-147`](/snek/src/main.rs#L141-L147) so developer laptops, CI runners, and external repositories do not silently consume 100 GB; document setting `SNEK_CACHE_GB` (e.g., `100`) on shared multi-agent hosts in [`docs/proving.md`](/docs/proving.md).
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

4. **Safely age-prune stale `rattle/` toolchains and `rattle/remote/*` trees:**
   - Skip `~/.cache/snek/rattle` entirely if it is a symlink (`!rattle.is_symlink()`, matching `runners` and `hosted` in [`snek/src/store/collect.rs:133`](/snek/src/store/collect.rs#L133), [`165`](/snek/src/store/collect.rs#L165)) so test fixtures like `rattle/test.sh` and `rattle/test_runner.sh` that symlink the host's real `rattle/` directory cannot prune it.
   - Maintain a writable last-used stamp file beside each toolchain commit directory (e.g., `rattle/<commit>.used`), touched whenever [`toolchain::fetch`](/snek/src/toolchain.rs#L26) or [`Sandbox::new_with_images`](/snek/src/sandbox.rs#L112) uses that commit (because `rattle/<commit>` itself is frozen `0555`/`0444` at install time and its mtime never advances).
   - Pin the active toolchain commit in the live run's `pins` file using a 64-hex `Digest` key (`Digest::of_parts([b"rattle-commit\0", commit.as_bytes()])`) so `collect::pins`'s 64-hex line format stays unchanged while protecting any commit in use by a live run; also exclude the current checkout's pinned commit when invoked from a repo.
   - In `store::collect`, match **only** 40-hex commit directory names under `rattle/` (ignoring sibling directories such as `rattle/roots` and `rattle/remote`). When a commit directory has no `.used` stamp yet (e.g., installed by an older `snek`), create its `.used` stamp and skip evicting it on that pass so its age counts from first sight and concurrent older `snek` binaries are never raced. Age-evict a 40-hex `rattle/<commit>` directory only when unpinned AND its `.used` stamp exceeds `limits.age`, **thawing** the frozen `0555` directory tree (`0700` dirs) before `remove_dir_all` (and removing the sibling `.used` stamp). Age-evict `rattle/remote/*` directories only after `try_lock()` succeeds on the sibling `.lock` file from [`rattle/on.sh:10-16`](/rattle/on.sh#L10-L16) and mtime exceeds `limits.age`. Count all freed bytes in `Collected`.

5. **Verification (proven vs tested):**
   - **Proven:** None (host Rust tooling in `snek` only; no Rattle MIR changes).
   - **Tested only:** Add unit tests in `snek/src/store/collect/test.rs` and `snek/src/checked/test.rs` covering: (a) throttled `tidy()` vs immediate `snek cache prune`, (b) concurrent `Store::find` / `Store::pack` not blocked during Phase 1 scan and newly pinned entries spared in Phase 2, (c) `checked/` marker hit failing closed when any recorded step receipt is corrupted/deleted or any recorded object is missing while sparing unrelated worktree markers during eviction, and (d) age-pruning of frozen `0555` `rattle/<commit>` directories (thawed before removal, sparing recently stamped, live-pinned, and symlinked `rattle/` trees) and unlocked `rattle/remote/*` directories (sparing locked ones). Run `cargo test -p snek` and `just ci`.

## Related

- [Add configurable SNEK_JOBS concurrency cap and hard-link proof staging](/quest/m9/snek-concurrency-governor-and-hardlink-staging.md) - companion multi-agent concurrency improvements in `snek`
