# [M] Expand mir2llvm-tv shipping crate coverage and add optional snek tv CLI

## Goal

Extend `mir2llvm-tv` from a 10-crate in-repo check into a reusable validation gate for all shipping cores — both inside `rattle2` and in graduated downstream repositories (`moq`, `kodecs`, `klaw`):

1. **Optional `snek tv [CRATE...]` subcommand:** wire `mir2llvm-tv` behind an optional Cargo feature (`tv`) on [`snek`](/snek/Cargo.toml) (following the existing `rs`/`llvm`/`ffi`/`release` feature pattern) so any repo with `snek.toml` + proven `.rpkg.zst` bundles can run SMT translation validation directly (`snek tv CRATE --target x86_64-linux,wasm32`), failing loud with clear instructions when `z3`/`bitwuzla` are missing from `PATH`.
2. **Broader shipping crate coverage in [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml):** add the remaining shipping `[rs]`-exported cores in `rattle2` (`moq_route`, `qmux`, `kuic_connection`, `kodecs_h264`, `flate`, `moq_model`, `moq_jitter`, `moq_json`, `moq_msf`, `moq_mux_core`) with zero `refused` or `timeout` functions, fixing any real `mir2llvm` or `mir2llvm-tv` gaps uncovered along the way.
3. **Strict CI cost ceiling:** keep everyday `just ci` fast by splitting heavyweight crates into their own path-scoped gate if needed so unrelated PRs pay **0s** and `mir2llvm` PRs stay within a tight, profiled CPU budget.

Non-goals: requiring `z3`/`bitwuzla` in default `snek` release binaries or normal `snek prove`/`snek c`/`snek js` workflows, silently skipping refused/timed-out functions, or adding shadow ports for already-graduated crates (`kodecs_h265`/`rbsp` validate in `moq-dev/kodecs` via `snek tv` once shipped).

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Expand `coverage.toml` to remaining shipping cores AND add an optional `snek tv` CLI command so graduated repos (`moq`, `kodecs`, `klaw`) can validate their own crates in CI/release, keeping CI CPU bounded via path-scoped/split gates (rejected: expanding `coverage.toml` only with no external CLI; adding `snek tv` without expanding `rattle2` coverage).
- ✅ Keep `snek tv` opt-in behind a `tv` feature (included in workspace dev builds; enabled in release builds only if binary size overhead is negligible — verify before enabling in release archives) and require external `z3`/`bitwuzla` on `PATH` rather than bundling solvers.

Implementation steps:

1. **Add `snek tv` subcommand ([`snek/Cargo.toml`](/snek/Cargo.toml), [`snek/src/main.rs`](/snek/src/main.rs), `snek/src/tv.rs`):**
   - Add `tv = ["llvm", "dep:mir2llvm-tv"]` to [`snek/Cargo.toml`](/snek/Cargo.toml) (included in workspace `default` features alongside `rs`, `llvm`, `ffi`, `release`).
   - Implement `snek tv [CRATE...] [--target x86_64-linux|aarch64-linux|wasm32] [--report FILE] [--dump-smt DIR] [--timeout SECS]` reading each crate's `snek.toml` and verified `.rpkg.zst` (including external/graduated repo layouts using `snek`'s existing `Repo`/`Reader` package resolution).
   - Print per-crate validated/unreached/refused/timeout/failed counts and solver timing, exiting non-zero on any failure, timeout, or refusal (unless explicitly allowlisted via an optional `--coverage FILE` manifest like `mir2llvm-tv/coverage.toml`).
   - Check `z3` / `bitwuzla` availability up front and emit an actionable error message (`nix develop .#tv` or install Z3/Bitwuzla) when missing.
   - Add unit/integration tests in `snek` covering CLI dispatch, missing-solver refusal, and validation of a small crate (`spike`).

2. **Expand [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml) to shipping cores:**
   - Run `mir2llvm-tv` across `flate`, `kodecs_h264`, `moq_json`, `moq_msf`, `moq_mux_core`, `moq_jitter`, `moq_model`, `moq_route`, `qmux`, and `kuic_connection` on both `x86_64-linux` and `wasm32`.
   - Fix any legitimate missing lowering/TV rules encountered (do **not** weaken `mir2llvm-tv`'s strict allowlist or add `refused` entries for bugs; only list genuinely untranslatable exports such as 64-bit-only exports on `wasm32`, matching `boundary`'s precedent).
   - Profile walk time, unique SMT question count (after cross-crate deduplication in [`verdict::settle`](/mir2llvm-tv/src/verdict.rs#L65-L78)), and total solver CPU time per crate.

3. **CI gate tiering to keep `just ci` cheap ([`quest.toml`](/quest.toml#L705-L746), [`just/llvm.just`](/just/llvm.just)):**
   - Measure total `[tests.mir2llvm-tv]` wall and CPU time with the expanded crate set:
     - If the full expanded set completes in `<= 25s` wall / low CPU (thanks to cross-crate SMT question deduplication), keep one `[tests.mir2llvm-tv]` gate.
     - Otherwise, split cleanly into:
       - `[tests.mir2llvm-tv]` (fast gate, `<= 15s`): existing 10 crates + fast shipping crates (`flate`, `moq_json`, `moq_msf`, `moq_mux_core`, `moq_jitter`, `kodecs_h264`).
       - `[tests.mir2llvm-tv-heavy]` (path-scoped gate watching `mir2llvm/src/**`, `mir2llvm-tv/**`, `rattle-ir/**`, `rattle-lower/**`, and only `moq_route`/`qmux`/`kuic_connection`/`moq_model`'s `mir/**`): runs the remaining heavy cores without penalizing unrelated crate PRs.
   - Update [`docs/mir2llvm.md`](/docs/mir2llvm.md#each-function-against-its-mir) and [`docs/development.md`](/docs/development.md) with `snek tv` usage and updated validated crate/function counts.

## Related

- [Validate AArch64, CPU feature matrices, and multi-unit splitting in mir2llvm-tv](/quest/m12/mir2llvm-tv-arm64-features-and-units.md) - sibling `m12` quest extending targets and `units.rs`
- [Validate C Binding (crossing.rs) and web (web.rs) export shims in mir2llvm-tv](/quest/m12/mir2llvm-tv-crossing-and-web-shims.md) - sibling `m12` quest covering `[c]` and `web` shims
- [Add two-tier differential MIR fuzzer across interpreter, mir2llvm -O0/-O3, mir2rs, and mir2llvm-tv](/quest/m12/mir2llvm-differential-fuzzer.md) - complementary differential oracle

## Hosts

- linux - runs `mir2llvm-tv` (`nix develop .#tv` with Z3 and Bitwuzla) and `just ci`
