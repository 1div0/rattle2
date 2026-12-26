# [S] Replace rattle/sandbox.sh with snek sandbox and delete steps.py's dead file cache

## Goal

Eliminate the duplicate `bwrap` sandbox implementation in [`rattle/sandbox.sh`](/rattle/sandbox.sh) by exposing [`snek/src/sandbox.rs`](/snek/src/sandbox.rs) through a `snek sandbox` subcommand, migrating all remaining shell/Python script callers off `rattle/sandbox.sh`, deleting `rattle/sandbox.sh`, and deleting the dead `RATTLE_COMMIT=""` plumbing and unused file cache (`once()`/`key_of()`) in [`rattle/steps.py`](/rattle/steps.py).

Non-goals: changing the bubblewrap isolation guarantees, Nix root closure (`nix/rattle-root.nix`), or Rattle proof cache keys.

Proven vs tested: Rattle proves 64-bit MIR; the sandbox driver and helper scripts are **tested** only (while enforcing that proof steps cannot read unhashed host files).

## Plan

### Current duplication

- [`rattle/sandbox.sh`](/rattle/sandbox.sh) and [`snek/src/sandbox.rs`](/snek/src/sandbox.rs) independently implement the exact same Linux bubblewrap setup: `bwrap` discovery and AppArmor namespace check, Nix root resolution, `flock`-guarded `ldconfig` cache generation (`roots/<name>.ld.so.cache`), `/etc/passwd` and `/etc/hosts` synthesis, and `--unshare-*`/`--ro-bind` flag assembly.
- Over twenty scripts and configs still invoke `rattle/sandbox.sh` directly ([`rattle/bootstrap.sh`](/rattle/bootstrap.sh), [`rattle/stdlib.sh`](/rattle/stdlib.sh), [`rattle/stdlib32/run.sh`](/rattle/stdlib32/run.sh), [`rattle/native_cargo.sh`](/rattle/native_cargo.sh), [`rattle/native_ffi.sh`](/rattle/native_ffi.sh), [`rattle/wait.sh`](/rattle/wait.sh), [`rattle/fanout.sh`](/rattle/fanout.sh), [`rattle/kuic_packets.sh`](/rattle/kuic_packets.sh), [`rattle/corpus.py`](/rattle/corpus.py), [`rattle/corpus/third_party.sh`](/rattle/corpus/third_party.sh), [`rattle/cancellation/sim.py`](/rattle/cancellation/sim.py), [`rattle/lockdown/test.sh`](/rattle/lockdown/test.sh), [`rattle/mir2wasm/tests/compiler.py`](/rattle/mir2wasm/tests/compiler.py), [`rattle/native_relay/run.sh`](/rattle/native_relay/run.sh), [`rattle/snek_bench/run.sh`](/rattle/snek_bench/run.sh), [`rattle/snek_runner/image.sh`](/rattle/snek_runner/image.sh), [`rattle/snek_runner/snek.toml`](/rattle/snek_runner/snek.toml), [`rattle/thread_costs/measure.py`](/rattle/thread_costs/measure.py), [`rattle/test.sh`](/rattle/test.sh), [`rattle/first_programs.sh`](/rattle/first_programs.sh), [`rattle/kongest.sh`](/rattle/kongest.sh), [`just/spikes.just`](/just/spikes.just), plus documentation in [`rattle/GUIDE.md`](/rattle/GUIDE.md)).
- [`snek/src/sandbox.rs`](/snek/src/sandbox.rs) still exports an empty `RATTLE_COMMIT=""` environment variable solely because [`rattle/steps.py`](/rattle/steps.py) retains legacy `once()`/`key_of()` file-caching code whose own docstring notes `snek` never uses it.

### Implementation

1. **Add `snek sandbox` CLI subcommand in [`snek/src/main.rs`](/snek/src/main.rs) backed directly by [`snek/src/sandbox.rs`](/snek/src/sandbox.rs):**
   - Support the required sandbox mount/isolation flags (`--offline`, `--empty-home`, `--build <DIR>`, `--proofs`, `--read-proofs`, `--proofs-in <DIR>`, repeatable `--bind <FROM> <TO>` and `--ro-bind <FROM> <TO>`, followed by `-- <COMMAND>...`), reusing `Sandbox`'s single `bwrap`, Nix-root, and `ld.so.cache` implementation.
   - Note that [`rattle/snek.sh`](/rattle/snek.sh) builds core `snek` with Cargo without needing Rattle, so even bootstrap scripts ([`rattle/bootstrap.sh`](/rattle/bootstrap.sh), [`rattle/stdlib.sh`](/rattle/stdlib.sh)) can invoke `rattle/snek.sh sandbox ...` on a fresh checkout.
2. **Migrate all callers and delete [`rattle/sandbox.sh`](/rattle/sandbox.sh):**
   - Update all script callers and [`rattle/GUIDE.md`](/rattle/GUIDE.md) to use `rattle/snek.sh sandbox` (or `$SNEK_BIN sandbox` when invoked from `just` or `snek`), update [`rattle/snek_runner/snek.toml`](/rattle/snek_runner/snek.toml)'s `[foreign] sources` to track `snek/src/sandbox.rs` in place of `rattle/sandbox.sh`, then delete `rattle/sandbox.sh` and remove it from [`quest.toml`](/quest.toml) input lists.
3. **Delete dead `RATTLE_COMMIT` and [`rattle/steps.py`](/rattle/steps.py) cache plumbing:**
   - Remove `RATTLE_COMMIT` injection from [`snek/src/sandbox.rs`](/snek/src/sandbox.rs) and remove the dead `once()` / `key_of()` / `RATTLE_COMMIT` cache path from [`rattle/steps.py`](/rattle/steps.py) (keeping `steps.py stdlib` working cleanly under `snek sandbox`).

### Checks

- Add unit/integration tests for `snek sandbox` verifying `--offline`, `--empty-home`, `--ro-bind`, `--bind`, `--proofs`/`--read-proofs`, and exit-code propagation.
- Run the migrated scripts (`rattle/wait.sh`, `rattle/fanout.sh`, `rattle/native_ffi.sh`, and `just ci` / `quest test` on x86-64 Linux) to verify one sandbox path works across proofs, native binaries, and corpus/benchmark scripts.

## Related

- [Unify snek's disk caches under Store and delete dead compatibility shims](/quest/m9/unify-snek-caches-and-drop-legacy-shims.md) - complementary `snek` tooling cleanup
- [Portable paths and scripts for snek on Windows](/quest/m9/snek-windows-path-and-script-portability.md) - reduces shell-script sprawl in `rattle/`

## Hosts

- linux - bubblewrap sandbox only runs on Linux
- x86_64 - required to exercise `rattle/wait.sh`, `rattle/fanout.sh`, `rattle/native_ffi.sh`, and `steps.py`
