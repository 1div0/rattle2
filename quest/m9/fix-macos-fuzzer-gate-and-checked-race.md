# [S] Fix macOS fuzzer gate break, fuzzer CI overhead, checked::OWN race, and stale docs

## Goal

Fix four regressions and factual drifts created by the interaction of PRs [#633](https://github.com/kixel-ai/snek/pull/633), [#587](https://github.com/kixel-ai/snek/pull/587), [#657](https://github.com/kixel-ai/snek/pull/657), [#695](https://github.com/kixel-ai/snek/pull/695), and [#635](https://github.com/kixel-ai/snek/pull/635):

1. **Unbreak `[tests.mir2llvm-fuzz-rt]` on ARM64 macOS:** gate Tier-2 fuzzing (`--tier2`, which requires Linux `bwrap` and ELF64 `rattle/corpus/stage.sh`) on Linux proving hosts instead of bare `snek toolchain --can-prove` (which PR [#587](https://github.com/kixel-ai/snek/pull/587) enabled on `aarch64-darwin` 17 minutes after PR [#633](https://github.com/kixel-ai/snek/pull/633) merged).
2. **Eliminate `mir2llvm-fuzz` gate contention and redundant Nix/Cargo spawns:** remove nested `quest gate` inside [`mir2llvm-fuzz/run.sh`](/mir2llvm-fuzz/run.sh), give `[tests.mir2llvm-fuzz]` and `[tests.mir2llvm-fuzz-rt]` dedicated per-task `CARGO_TARGET_DIR`s (`.tmp/targets/mir2llvm-fuzz` and `.tmp/targets/mir2llvm-fuzz-rt`) so they stop contending on shared `target/.cargo-lock`, and collapse the 3× `nix develop .#tv` + `nix/with-llvm.sh` spawns in [`quest.toml`](/quest.toml) into one shell entry per task.
3. **Fix the macOS `OWN: OnceLock<File>` data race:** replace the unsynchronized shared `File` seek/read in [`snek/src/checked.rs`](/snek/src/checked.rs) (`rewind()` + `hash(file)`) with hashing the running executable once in `open_own()` into `OnceLock<Digest>`.
4. **Sync stale proving-host and `mir2llvm-tv` claims:** update [`README.md`](/README.md), [`site/public/index.html`](/site/public/index.html), [`site/public/llms.txt`](/site/public/llms.txt), and [`docs/mir2llvm.md`](/docs/mir2llvm.md) to reflect native ARM64 macOS proving ([#587](https://github.com/kixel-ai/snek/pull/587)) and current `mir2llvm-tv` crate/target coverage ([#688](https://github.com/kixel-ai/snek/pull/688), [#695](https://github.com/kixel-ai/snek/pull/695), [#635](https://github.com/kixel-ai/snek/pull/635)).

Non-goals: building a macOS sandbox layer for `mir2llvm-fuzz --tier2` (keep `--tier2` Linux-only), broadening `mir2llvm-fuzz` CI seed counts, or redesigning `site/`.

## Plan

Decided 2026-12-29 (maintainer, `/quest-plan` 24h PR audit):
- ✅ Keep `mir2llvm-fuzz --tier2` Linux-only (`[ "$(uname -s)" = Linux ] && rattle/snek.sh toolchain --can-prove`) rather than adding a macOS corpus staging/sandbox path, and bundle the fuzzer gate cleanup, macOS `checked::OWN` fix, and immediate post-`#587`/`#695`/`#635` doc/site sync into one `[S]` stabilization quest (rejected: building a Darwin `bwrap` substitute; leaving macOS `just ci` broken on `[tests.mir2llvm-fuzz-rt]`).

Implementation steps:

1. **Fix macOS `--tier2` gating and fuzzer gate overhead ([`quest.toml`](/quest.toml), [`mir2llvm-fuzz/run.sh`](/mir2llvm-fuzz/run.sh)):**
   - In [`quest.toml`](/quest.toml) (`[tests.mir2llvm-fuzz-rt]`) and [`mir2llvm-fuzz/run.sh`](/mir2llvm-fuzz/run.sh): check `[ "$(uname -s)" = Linux ] && rattle/snek.sh toolchain --can-prove` before entering `--tier2` (keeping the clear Linux-only diagnostic message).
   - Remove the recursive `quest gate` call from [`mir2llvm-fuzz/run.sh`](/mir2llvm-fuzz/run.sh) (keep `quest gate` in [`just/llvm.just`](/just/llvm.just) for interactive `just fuzz-mir`, not inside the script called by `quest.toml` gates).
   - Set distinct `CARGO_TARGET_DIR="$PWD/.tmp/targets/mir2llvm-fuzz"` and `CARGO_TARGET_DIR="$PWD/.tmp/targets/mir2llvm-fuzz-rt"` on the two `quest.toml` tasks, build the test/fuzzer binary once per task, and enter `nix develop .#tv --command nix/with-llvm.sh ...` once per task instead of 3×.

2. **Fix macOS `checked::OWN` race ([`snek/src/checked.rs`](/snek/src/checked.rs)):**
   - On `#[cfg(target_os = "macos")]`, compute `hash(&file)` once inside `open_own()` and store `Digest` in `static OWN: OnceLock<Digest>` (so `own()` returns a `Copy` digest with zero shared file-offset mutation).
   - Add a multi-threaded unit test in [`snek/src/checked/test.rs`](/snek/src/checked/test.rs) calling `own()` / `Tree::of` concurrently across threads and asserting identical digests.

3. **Sync stale factual claims ([`README.md`](/README.md), [`site/public/index.html`](/site/public/index.html), [`site/public/llms.txt`](/site/public/llms.txt), [`docs/mir2llvm.md`](/docs/mir2llvm.md)):**
   - Update [`README.md`](/README.md) (proving-host sentence and `mir2llvm-tv` coverage sentence), [`docs/mir2llvm.md`](/docs/mir2llvm.md) (`--lines` host list if ARM64 macOS supports `just lines`, else note Linux-only explicitly), [`site/public/index.html`](/site/public/index.html) (proving hosts and `Validated` count/targets), and [`site/public/llms.txt`](/site/public/llms.txt) (`mir2llvm-tv` crate/target count), keeping proven vs. SMT-validated vs. tested boundaries exact.

4. **Verification (proven vs tested):**
   - **Proven:** No Rattle crate sources or MIR change.
   - **Tested only:** Run `just docs`, `quest check`, `cargo test -p snek checked`, `[tests.mir2llvm-fuzz]` and `[tests.mir2llvm-fuzz-rt]` on Linux, and verify on `aarch64-darwin` (`mini`) that `checked` tests pass concurrently and `[tests.mir2llvm-fuzz-rt]` skips cleanly without invoking `bwrap`.

## Related

- [Release snek-v0.3.0 with macOS proving and universal LLVM backend fallback](/quest/m19/release-snek-v0-3-0.md) - good to land before cutting `snek-v0.3.0` so the macOS binary ships without the `checked::OWN` race
- [Add two-tier differential MIR fuzzer across interpreter, mir2llvm -O0/-O3, mir2rs, and mir2llvm-tv](https://github.com/kixel-ai/snek/pull/633) - culprit PR for macOS gate interaction and fuzzer gate overhead
- [Enable native aarch64-darwin proving on macOS via mir2llvm](https://github.com/kixel-ai/snek/pull/587) - culprit PR for `checked::OWN` race and stale proving-host claims

## Hosts

- linux - verifies `[tests.mir2llvm-fuzz]`, `[tests.mir2llvm-fuzz-rt]`, and `just ci`
- macos - verifies `checked::OWN` concurrency test and clean `[tests.mir2llvm-fuzz-rt]` skip on `aarch64-darwin`
