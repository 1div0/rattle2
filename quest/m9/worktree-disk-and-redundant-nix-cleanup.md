# [S] Cut per-worktree .tmp bloat and redundant nix develop .#llvm spawns

## Goal

Shrink per-worktree `.tmp/` disk bloat after `just ci` (measured at 6.8 GB in a single worktree vs 59 MB clean) by ~2.4+ GB and eliminate ~25+ redundant `nix develop .#llvm` / `nix shell nixpkgs#binaryen` evaluations per gate run that contend on the Nix daemon across concurrent agents:

1. Clean up ephemeral gate outputs on success: `.tmp/mir2llvm/variants` (~1.0 GB), `.tmp/generated` (~293 MB), and `.tmp/proofs/*.mir` (~1.1 GB on `prove --check`).
2. Deduplicate `snek` builds in [`quest.toml`](/quest.toml) and [`rattle/test_runner.sh`](/rattle/test_runner.sh) so `[setup.mir]`, ARM64 `[tests.prove]` ([`quest.toml:203`](/quest.toml#L203)), `[tests.standalone]` ([`quest.toml:220-221`](/quest.toml#L220-L221)), and `test_runner.sh` reuse `.tmp/targets/setup` instead of creating an extra default `target/` directory.
3. Guard `nix develop .#llvm` and `nix shell nixpkgs#binaryen` behind tool-presence checks (since [`nix/shells/default.nix`](/nix/shells/default.nix) already ships LLVM 23 `llvmTools`, `MIR2LLVM_CLANG`, and `pkgs.binaryen`) and batch repeated Nix calls in [`ffi/release/consume.sh`](/ffi/release/consume.sh).

Non-goals: removing `nix/shells/llvm.nix` (still needed for standalone users and `pkgs.perf`), consolidating the 11+ per-task `.tmp/targets/*` and `.tmp/targets/crates/*` Cargo directories (tracked in [`consolidate-gate-target-dirs.md`](/quest/m9/consolidate-gate-target-dirs.md)), or changing React Native / `rust2` targets (tracked separately in [`remove-react-native.md`](/quest/m13/remove-react-native.md) and [`delete-rust2.md`](/quest/m14/delete-rust2.md)).

## Plan

1. **Clean up ephemeral gate artifacts on pass:**
   - In [`mir2llvm/tests/check.rs:124`](/mir2llvm/tests/check.rs#L124) and [`check.rs:347-370`](/mir2llvm/tests/check.rs#L347-L370), remove each passing job's `variants/<name>` directory (or remove `.tmp/mir2llvm/variants` when `run_all` succeeds) unless `KEEP=1` is set, keeping failing job directories intact for debugging (~1.0 GB saved per worktree).
   - In [`quest.toml`](/quest.toml) `[tests.emit]`, pass `--out "$out/<crate>"` into a `mktemp -d .tmp/emit.XXXXXX` with `trap 'rm -rf "$out"' EXIT` instead of leaving ~293 MB behind in `.tmp/generated`.
   - In [`snek/src/main.rs:1189-1193`](/snek/src/main.rs#L1189-L1193), skip materializing exported `.mir` files into `.tmp/proofs/` when `answers == Answers::Check` and neither `--executable`, `--o3`, `--write`, nor `--out` was requested (~1.1 GB saved per worktree). Verify `snek` tests and `just ci` still pass without stale `.tmp/proofs/*.mir` assumptions.

2. **Deduplicate `snek` builds and default `target/` creation:**
   - In [`quest.toml:36-71`](/quest.toml#L36-L71), have `[setup.mir]` depend on or share `[setup.snek]`'s binary without running a duplicate `cargo build` when `[setup.snek]` already ran (or keep a shared `snek-bin` setup).
   - In [`quest.toml:203`](/quest.toml#L203) (ARM64 `[tests.prove]`), pass `--target-dir "$PWD/.tmp/targets/setup"` (or `CARGO_TARGET_DIR="$PWD/.tmp/targets/setup"`) to `cargo test -q -p snek --bin snek runner:: -- --ignored` so ARM64 `[tests.prove]` does not materialize a leaked default `target/` directory.
   - In [`quest.toml:213-221`](/quest.toml#L213-L221), add `"snek"` to `[tests.standalone]`'s `after` list and pass `"$PWD/.tmp/targets/setup/debug/snek"` to `snek/tests/standalone.sh` instead of running `cargo build -q -p snek` into default `target/`.
   - In [`rattle/test_runner.sh:45-49`](/rattle/test_runner.sh#L45-L49), pass `--target-dir "${CARGO_TARGET_DIR:-$PWD/.tmp/targets/setup}"` (or set `CARGO_TARGET_DIR`) for both the fallback `cargo build` (line 46) and `cargo test -q -p snek --bin snek runner:: -- --ignored` (line 49) so `[tests.prove]` does not create a second `target/` directory.

3. **Skip redundant `nix develop .#llvm` and `nix shell nixpkgs#binaryen` when tools are already on `PATH` (preserving Darwin's LLVM 23 ASan shell):**
   - [`nix/shells/default.nix:13-17`](/nix/shells/default.nix#L13-L17), [`72`](/nix/shells/default.nix#L72), [`74`](/nix/shells/default.nix#L74), and [`89`](/nix/shells/default.nix#L89) already provide LLVM 23 `llvmTools`, `MIR2LLVM_CLANG`, and `pkgs.binaryen`. However, on macOS (`Darwin`), the default shell keeps clang 21 ahead on `PATH` for `mbx` sharing while AddressSanitizer requires LLVM 23 `clang` ([`quest.toml:1101-1104`](/quest.toml#L1101-L1104), [`snek-ffi/programs.sh:24-25`](/snek-ffi/programs.sh#L24-L25)).
   - Guard `nix develop .#llvm --command` behind `[ -n "${MIR2LLVM_CLANG:-}" ] && command -v llc >/dev/null 2>&1` (matching [`rattle/test.sh:10`](/rattle/test.sh#L10)) ONLY for commands that invoke LLVM tools via `MIR2LLVM_CLANG`/`llc`/`opt`/`lld` (not `clang` ASan linking on Darwin):
     - [`quest.toml`](/quest.toml) (`prove` on arm64, `mir2llvm`, `mir2llvm-web`) — **keep** `[tests.crates]`'s Darwin `nix develop .#llvm` ([`quest.toml:1101-1104`](/quest.toml#L1101-L1104)) intact so macOS ASan continues linking with LLVM 23 `clang`,
     - [`snek-ffi/programs.sh:59`](/snek-ffi/programs.sh#L59) — **keep** Darwin's `compile_c`/`compile_cpp` `nix develop .#llvm` ([`snek-ffi/programs.sh:24-25`](/snek-ffi/programs.sh#L24-L25)) intact (or guard on `clang --version` being LLVM 23),
     - [`snek-ffi/python/build.sh:29`](/snek-ffi/python/build.sh#L29), [`snek-ffi/kotlin/test.sh:28`](/snek-ffi/kotlin/test.sh#L28), [`snek-ffi/javascript/test.sh:73`](/snek-ffi/javascript/test.sh#L73), and [`snek-ffi/swift/test.sh:16`](/snek-ffi/swift/test.sh#L16).
   - For the `clang -print-resource-dir` probes in [`snek-ffi/python/test.sh:43`](/snek-ffi/python/test.sh#L43) and [`snek-ffi/javascript/test.sh:85`](/snek-ffi/javascript/test.sh#L85), do **not** use `$MIR2LLVM_CLANG` (which points to `clang-unwrapped` whose resource directory lacks `lib/linux` runtime libraries): on Linux, run plain `clang -print-resource-dir` directly when `clang` on `PATH` is the LLVM 23 wrapper from `llvmTools` (verifying the resolved `libclang_rt.asan-*.so` exists), and keep `nix develop .#llvm --command clang -print-resource-dir` on Darwin (or when `clang` is not LLVM 23).
   - In [`snek/src/ffi/pack.rs:514-534`](/snek/src/ffi/pack.rs#L514-L534), have `llvm_shell()` return `std::env::vars_os().collect()` directly when `MIR2LLVM_CLANG` is set and `llc` is on `PATH`, falling back to `nix develop .#llvm` only when absent. In [`pack.rs:682-696`](/snek/src/ffi/pack.rs#L682-L696), invoke `snek js` directly without `nix shell --inputs-from . nixpkgs#binaryen` when `wasm-opt` is already available in `shell`.
   - In [`ffi/release/consume.sh:188-192`](/ffi/release/consume.sh#L188-L192), combine the 4 `nix build` invocations in `use_python` into a single `nix build --inputs-from "$repo" --no-link --print-out-paths` call, and in `use_cpp` ([`consume.sh:86-87`](/ffi/release/consume.sh#L86-L87), [`152`](/ffi/release/consume.sh#L152)) run all three `cmake` invocations inside one `nix shell` subshell instead of spawning `nix shell nixpkgs#cmake` three times.

4. **Verification (proven vs tested):**
   - **Proven:** None (build/test scripts and host CLI plumbing only; no Rattle MIR changes).
   - **Tested only:** Run `just ci`, verify `.tmp/mir2llvm/variants`, `.tmp/generated`, `.tmp/proofs/*.mir`, and default `target/` are absent after a clean gate pass, and verify scripts still fall back to `nix develop .#llvm` when `MIR2LLVM_CLANG` is unset.

## Related

- [Measure and consolidate quest.toml and snek test Cargo target directories](/quest/m9/consolidate-gate-target-dirs.md) - consolidates the 11+ `.tmp/targets/*` directories and audits `.tmp/targets/crates/*`
- [Narrow quest.toml FFI blast radius, remove double packing, and parallelize serial FFI scripts](/quest/m9/narrow-gate-blast-radius-and-ffi-parallelism.md) - touches overlapping FFI scripts and `quest.toml`
- [Remove React Native target from snek ffi, snek c, and docs](/quest/m13/remove-react-native.md) - concurrent PR editing `snek-ffi/javascript/test.sh`, `ffi/release/consume.sh`, and `quest.toml`
- [Remove rust2, and say what it still holds](/quest/m14/delete-rust2.md) - concurrent PR removing `.tmp/target-ffi` and `rust2-ffi` from `quest.toml`
