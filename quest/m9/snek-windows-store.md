# [S] Fix snek Windows cache lease locking, drop order, and store tests

## Goal

Fix `snek`'s Windows cache lease/locking lifecycle, `Store` drop ordering, and `#[cfg(unix)]` test gating so `Store::open`, concurrent `collect` with live pins, and `cargo test --locked -p snek --bin snek store::` (plus the compilable Windows `snek` test suite) pass on Windows 11 while preserving Unix symlink, permission, and `Stamp` coverage.

Non-goals: Windows Rattle proving (`bwrap`/sandbox execution) or implementing Windows `Stamp` semantics (`snek/src/seen.rs:51-54` intentionally returns `None` on non-Unix).

## Plan

Treat the compile-time Unix-import failure and the runtime Windows mandatory-locking failure (`OS error 33`) as two distinct defects: keep the live-pin lock invariant intact rather than weakening or dropping locks, and verify on Windows 11 rather than shipping a compile-only skip.

1. **Separate lease identity and object unpack locks from locked data files**
   - Decided 2026-12-27 (afk, /quest-afk): Pair each `<name>.lock` file directly with scratch directory `runs/<name>` (deriving the directory from the lock stem rather than writing the scratch path into `<name>.lock`), and in `leases()` ([`snek/src/store.rs:570-590`](/snek/src/store.rs#L570-L590)) resolve `runs/<name>` directly for live leases, falling back to reading `.lock` contents only when `!is_live` (dead/unlocked) so legacy dead locks ([`snek/src/store/test.rs:407-427`](/snek/src/store/test.rs#L407-L427)) still sweep cleanly. Neither `Store::open` ([`snek/src/store.rs:151-159`](/snek/src/store.rs#L151-L159)) nor concurrent `leases()` performs read/write I/O through a second handle on a locked `.lock` file, eliminating Windows mandatory-locking OS error 33. (Alternatives rejected: writing an unlocked sidecar file, which adds another file to create/sweep atomically; dropping legacy dead-lock sweeping, which breaks `only_the_folder_of_a_killed_run_is_swept` and upgrades from older caches.)
   - Eliminate the same mandatory-locking hazard on `objects/<digest>.zst` in `Store::file` ([`snek/src/store.rs:254`](/snek/src/store.rs#L254)), which takes an exclusive lock directly on the packed object file while concurrent `check`, `check_stamp`, and `verify` read that file through separate unlocked handles; lock a dedicated per-digest lock file instead so concurrent reads never hit Windows OS error 33 and report healthy objects as `Found::Damaged`.
   - Check lock-probing handle permissions on Windows 11 (`File::options().read(true).write(true)` vs `File::open` for `try_lock()` in `leases()`), keeping `gate` exclusive during `open`/`collect` and preserving the live-pin guarantee in [`snek/src/store/collect.rs:208-226`](/snek/src/store/collect.rs#L208-L226).

2. **Fix non-truncating lock opens, `Store` drop order, concurrent `persist`, and `set_modified` permissions**
   - Decided 2026-12-27 (afk, /quest-afk): Use one shared non-truncating lock-open helper (`File::options().read(true).write(true).create(true)`) at `gate()` ([`snek/src/store.rs:558-561`](/snek/src/store.rs#L558-L561)) and every other Windows-reachable create-then-lock site (`snek/src/seen.rs:149`, `snek/src/external.rs:135`, `snek/src/toolchain.rs:189`, `snek/src/upstream.rs:39`, plus `snek/src/runner/setup.rs:117` and `snek/src/sandbox.rs:329` for consistency). Fix `Store` ([`snek/src/store.rs:100-130`](/snek/src/store.rs#L100-L130)) drop ordering to run strictly in this sequence: save `seen` -> close the `lock` `File` handle -> delete `<name>.lock` -> close `pins` -> remove `runs/<name>` (`scratch`). Deleting `<name>.lock` before removing `runs/<name>/pins` preserves `pins()`'s race tolerance ([`snek/src/store/collect.rs:215-216`](/snek/src/store/collect.rs#L215-L216), which ignores missing `pins` only when `!it.lock.exists()`), while closing `lock` before unlinking `<name>.lock` and closing `pins` before removing `runs/<name>` satisfies Windows open-handle deletion rules. (Alternatives rejected: leaving `File::create` truncation, which fails against locked handles on Windows; removing `runs/<name>` before `<name>.lock`, which races `collect::pins()` into `"a run of an older snek goes on"`.)
   - Check concurrent `NamedTempFile::persist` replacement over `objects/<digest>.zst` and `steps/<key>` (`pack` at [`snek/src/store.rs:463`](/snek/src/store.rs#L463), `seal` at [`snek/src/store.rs:478`](/snek/src/store.rs#L478)) on Windows 11 (exercised by `runs_at_once_do_not_disturb_each_other`): because Windows `MoveFileExW(MOVEFILE_REPLACE_EXISTING)` can refuse replacing an open file with access denied, keep an existing target whose hash already matches or retry boundedly on Windows sharing violations.
   - Audit `stamp()` ([`snek/src/store.rs:413-416`](/snek/src/store.rs#L413-L416)) and its callers (`link` at `:274`, `share` at `:291`, `find` at `:400`, `root` at `:484`) plus [`snek/src/store/collect/test.rs:532`](/snek/src/store/collect/test.rs#L532). Note that Unix unpacked copies are `0o555` (read-only mode, where `futimens` still works on a read-only fd), while Windows `set_mode` is a no-op and `File::set_modified` requires write/attribute access; handle that without attempting write-open on `0o555` files on Unix.

3. **Gate Unix-only test fixtures precisely and fix Windows-hostile store test helpers**
   - Decided 2026-12-27 (afk, /quest-afk): Precisely `#[cfg(unix)]`-gate Unix-only symlink, mode-bit, and `Stamp::of`-dependent tests while keeping full `store::`, `store::collect::`, and live-lease pin coverage running on Windows. (Alternatives rejected: gating entire `store::` or `snek` test modules on `#[cfg(unix)]`, which would hide Windows store regressions.)
   - Exact sites to gate or adapt:
     - [`snek/src/repo/test.rs`](/snek/src/repo/test.rs): Unix `symlink` import (`:3`), `a_look_reads_what_a_run_does_and_sees_each_edit` (`:70-106`, calls `seen::test::settle` / `Stamp::of`), `a_link_is_refused` (`:110-120`), `a_file_replaces_a_link_and_follows_none` (`:161-173`), and the symlink sub-check inside `the_sources_of_foreign_code_are_all_that_git_would_have` (`:485-490`, keeping the non-symlink checks running on Windows). Also verify any `bash`-only helper like `the_shell_gets_the_pins` compiles and passes or is cleanly gated on Windows.
     - [`snek/src/seen/test.rs`](/snek/src/seen/test.rs): `settle` (`:5-10`, calls `Stamp::of(...).unwrap()`), `another_mode_or_file_shows` (`:46-61`, imports `PermissionsExt`), and the `Stamp::of`-dependent tests calling `noted()`/`:settle()` (`:32-123`).
     - [`snek/src/store/test.rs`](/snek/src/store/test.rs): `Stamp::of`-dependent tests `a_look_by_stamps_sees_all_that_was_written_to`, `a_run_reads_what_a_look_believes`, and `an_object_that_a_look_read_is_read_once` (`:115-183`).
     - [`snek/src/store/verify/test.rs`](/snek/src/store/verify/test.rs): in `it_finds_each_kind_of_damage_and_a_look_believes_it` (`:13-54`), gate only the `Stamp::of` / `Trust::Stamps` assertions on `#[cfg(unix)]` so the `verify` damage-detection coverage still runs under `store::` on Windows.
     - [`snek/tests/consumer.rs`](/snek/tests/consumer.rs): already file-gated `#![cfg(unix)]` at `:3` (covering `PermissionsExt` at `:279`); verify no other integration test under `snek/tests/` fails to compile on Windows.
     - [`snek/src/store/collect/test.rs`](/snek/src/store/collect/test.rs): adapt Windows-hostile helpers in `it_deletes_nothing_if_it_cannot_tell_what_a_run_uses` (`:424-441`, which removes `pins` while `run` holds an open `File` handle to it — simulate an older/corrupt run without unlinking an open handle on Windows, e.g. by holding a lock on a lease directory lacking/corrupting `pins`) and `a_damaged_entry_holds_no_object` (`:527-540`, open `steps/<key>` with write permission for `set_modified` at `:532`, matching `:681`).
   - Add a cross-platform (and explicitly Windows-exercised) test that opens a live lease, publishes/reads the scratch directory, runs a concurrent collector verifying live pins are preserved, drops the lease cleanly, and verifies `Store::open` and subsequent collection succeed after close.

4. **Verification**
   - On Windows 11: run `cargo test --locked -p snek --bin snek store::`, `cargo test --locked -p snek`, and a `snek cache verify` / `snek cache prune` smoke check.
   - On Linux/macOS: run `just ci` (`nix develop --command quest gate just ci`), confirming Unix symlink, permission, and `Stamp` tests still run and pass.
   - **Trust base:** `snek` is Rust bootstrapping code; all behavior here is **tested** (no Rattle MIR proof covers `snek/src/store.rs`).

## Hosts

- windows - verify Windows mandatory file locking, drop order, and store tests on Windows 11
- linux - verify Unix symlink/permission/stamp tests and `just ci`

## Closes

- https://github.com/kixel-ai/rattle2/issues/524

## Related

- [Harden snek staged runner, snek_runner trust boundary, process teardown, and release gates](/quest/m9/snek-staged-runner-hardening.md) - owns `#525`'s Windows regressions in `sandbox.rs`, `cores.rs`, and `process.rs`
- [snek-v0.1.1 release](https://github.com/kixel-ai/rattle2/releases/tag/snek-v0.1.1) - Windows `snek` cache reliability affects standalone releases
- [release-snek-v0-2-0.md](/quest/m19/release-snek-v0-2-0.md) - multi-arch `snek` release
