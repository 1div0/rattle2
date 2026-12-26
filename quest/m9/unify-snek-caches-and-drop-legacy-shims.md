# [S] Unify snek's disk caches under Store and delete dead compatibility shims

## Goal

Consolidate [`snek`](/snek/Cargo.toml)'s four separate disk caches (`store`, `mir/`, lockless `rs/`, and `~/.cache/rattle2-ci/`) under one cache root (`~/.cache/snek/`) with unified size/age limits, lease-locked pruning, and `snek cache verify` coverage; replace the hand-maintained `DECIDING` `include_str!` list in [`snek/src/tester/passes.rs`](/snek/src/tester/passes.rs) with automatic directory hashing in [`snek/build.rs`](/snek/build.rs); and delete dead pre-cutover compatibility shims in `snek`.

Non-goals: changing remote `mir.moq.dev` R2 object layout, changing proof step cache key derivation, or modifying `snek`'s proven native-Rattle kernel ([`snek-native-rattle.md`](/quest/m12/snek-native-rattle.md)).

Proven vs tested: Rattle proves 64-bit MIR; `snek`'s local disk caches and test-pass memoization are **tested** only (a cache miss only costs rebuild/re-test time and never changes what is proven).

## Plan

### Current cache fragmentation and stale shims

1. **Four separate disk-cache engines in `snek`:**
   - [`snek/src/store.rs`](/snek/src/store.rs) + [`snek/src/store/collect.rs`](/snek/src/store/collect.rs) + [`snek/src/store/verify.rs`](/snek/src/store/verify.rs): manages `~/.cache/snek/{objects,unpacked,steps,roots,runs,checked}` with lease locks, pinning, byte budgets, and `snek cache prune`/`verify`.
   - [`snek/src/mir.rs`](/snek/src/mir.rs): manages `~/.cache/snek/mir/` with its own `Seen` stamps; `store/collect.rs` deletes aged entries (including legacy `OLD_MIR = ".mir"`), but `mir/` is excluded from `Collected.left` byte budgets and skipped by `snek cache verify`.
   - [`snek/src/rs/cache.rs`](/snek/src/rs/cache.rs): manages `~/.cache/snek/rs/` with its own `sums` manifest and mtime LRU collector (`SHARE = 10`) **without** `Store`'s lease lock — its doc comment explicitly warns that concurrent pruning corrupts active readers ("Whoever reads an entry meanwhile finds it damaged") — and is skipped by `snek cache verify`.
   - [`snek/src/tester/passes.rs`](/snek/src/tester/passes.rs) + [`snek/src/tester.rs`](/snek/src/tester.rs): stores CI pass stamps in a separate root `~/.cache/rattle2-ci/` with its own hardcoded 30-day / 24-hour `.forget-stamp` sweep, completely invisible to `snek cache prune`, `--cache-days`, and `--cache-gb`.
2. **Manual `DECIDING` `include_str!` list ([`snek/src/tester/passes.rs`](/snek/src/tester/passes.rs)):**
   - `DECIDING: [(&str, &str); 11]` manually enumerates source files under `snek/src/{testing,tester}/` to invalidate CI pass keys when test harness logic changes; adding a new module under `tester/` or `testing/` silently misses cache invalidation unless manually registered.
3. **Legacy compatibility shims:**
   - [`snek/src/repo.rs`](/snek/src/repo.rs): `Tree::of` injects legacy `skipped = [...]` defaults for historical commits predating root `skipped`.
   - [`snek/src/mir.rs`](/snek/src/mir.rs): `Releases::or_base` falls back to GitHub Releases for pre-R2-cutover commits lacking `mir_url`.
   - [`snek/src/store/collect.rs`](/snek/src/store/collect.rs): `OLD_MIR = ".mir"` cleanup for pre-`.rpkg.zst` filenames.

### Implementation

1. **Unify cache roots, lease locking, pruning, and verification under `Store`:**
   - Move `tester/passes.rs`'s pass-stamp directory from `~/.cache/rattle2-ci/` into `~/.cache/snek/passes/` so one cache root is governed by `XDG_CACHE_HOME`, `snek cache prune`, `--cache-days`, and `--cache-gb`, deleting the standalone `.forget-stamp` background sweep.
   - Gate `rs/cache.rs` pruning on `Store`'s `gate` lock and fold `rs/` collection into [`snek/src/store/collect.rs`](/snek/src/store/collect.rs) with live-run lease awareness so concurrent `snek rs emit` / `snek test` readers never observe torn directories during pruning.
   - Include `mir/` and `rs/` in [`snek/src/store/verify.rs`](/snek/src/store/verify.rs) (`snek cache verify`, checking sha256/zstd integrity for `mir/` and `sums` digests for `rs/`) and account for `mir/`, `rs/`, and `passes/` in `snek cache prune` reporting (`Collected`).
2. **Auto-hash `tester/` and `testing/` in [`snek/build.rs`](/snek/build.rs):**
   - Extend [`snek/build.rs`](/snek/build.rs) (reusing the tree-hashing pattern of [`snek/build/translator.rs`](/snek/build/translator.rs)) to hash all non-test `.rs` files in `snek/src/digest.rs`, `snek/src/testing/`, and `snek/src/tester/` and emit `cargo::rerun-if-changed`, deleting the manual `DECIDING` `include_str!` array from [`snek/src/tester/passes.rs`](/snek/src/tester/passes.rs).
3. **Delete dead pre-cutover compatibility shims:**
   - Delete `Tree::of`'s pre-`skipped` injection shim in [`snek/src/repo.rs`](/snek/src/repo.rs), `Releases::or_base` in [`snek/src/mir.rs`](/snek/src/mir.rs), and `OLD_MIR` in [`snek/src/store/collect.rs`](/snek/src/store/collect.rs) (all current manifests define `skipped` and `mir_url`, and `.mir` filenames are retired in favor of `.rpkg.zst`).

### Checks

- Update and expand [`snek/src/store/collect/test.rs`](/snek/src/store/collect/test.rs), [`snek/src/store/verify/test.rs`](/snek/src/store/verify/test.rs), and [`snek/src/rs/cache/test.rs`](/snek/src/rs/cache/test.rs) to verify unified pruning, verification of damaged `mir/` and `rs/` entries, and lease-safe concurrent reads during prune.
- Add a unit test verifying `snek/build.rs`'s automatic tester hash covers every non-test file under `snek/src/tester/` and `snek/src/testing/`.
- Run `just ci` / `quest test` on `snek` (`tools`, `plans`, `emit`).

## Related

- [Replace rattle/sandbox.sh with snek sandbox and delete steps.py's dead file cache](/quest/m9/replace-sandbox-sh-with-snek-sandbox.md) - complementary `snek` tooling simplification
- [Run snek's proven decision kernel in native Rattle by default](/quest/m12/snek-native-rattle.md) - independent native-Rattle kernel cutover

## Hosts

- linux - runs `snek` cache and tester suites (`azure-arm`, `fedora`, or `desktop`)
