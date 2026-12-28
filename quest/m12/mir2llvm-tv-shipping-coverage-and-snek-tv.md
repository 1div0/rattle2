# [M] Expand mir2llvm-tv shipping crate coverage and add optional snek tv CLI

## Goal

Extend `mir2llvm-tv` from a 10-crate in-repo check into a reusable validation gate for shipping cores — both inside `rattle2` and in graduated downstream repositories (`moq`, `kodecs`, `klaw`):

1. **Optional `snek tv [CRATE...]` subcommand:** wire `mir2llvm-tv` behind an optional Cargo feature (`tv`, kept **out** of `default` so [`snek/release.sh`](/snek/release.sh) and Nix release builds stay lean until binary size overhead is checked) on [`snek`](/snek/Cargo.toml) so any repo with `snek.toml` + proven `.rpkg.zst` bundles can run SMT translation validation directly (`snek tv CRATE --target linux-x64,wasm32`, using `Target::named` spellings matching `snek c --target`), failing loud with clear instructions when `z3`/`bitwuzla` are missing from `PATH`.
2. **Broader shipping crate coverage in [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml):** add the longer-lived shipping `[rs]`-exported cores staying in `rattle2` (`flate`, `kodecs_h264`, `moq_model`, `moq_route`, `kuic_connection`) with zero `refused` or `timeout` functions, fixing any real `mir2llvm` or `mir2llvm-tv` gaps uncovered along the way.
3. **Strict CI cost ceiling:** keep everyday `just ci` fast by splitting heavyweight crates into their own path-scoped gate if needed so unrelated PRs pay **0s** and `mir2llvm` PRs stay within a tight, profiled CPU budget.

Non-goals: requiring `z3`/`bitwuzla` in default `snek` release binaries or normal `snek prove`/`snek c`/`snek js` workflows, silently skipping refused/timed-out functions, or adding shadow ports already scheduled for immediate retirement (`kodecs_h265`/`rbsp` are graduated, and Wave 1 crates `moq_json`/`moq_msf`/`moq_mux_core`/`moq_jitter`/`qmux` are scheduled for deletion by [`quest/m14/retire-wave1`](/quest/m14/retire-wave1/README.md) — validate those directly in `moq-dev/moq` via `snek tv` instead of adding churn to `coverage.toml`).

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`; refined in PR `#630` review):
- ✅ Expand `coverage.toml` to the longer-lived shipping cores (`flate`, `kodecs_h264`, `moq_model`, `moq_route`, `kuic_connection`) AND add an optional `snek tv` CLI command so graduated repos (`moq`, `kodecs`, `klaw`, including Wave 1 crates once retired) can validate their own crates in CI/release, keeping CI CPU bounded via path-scoped/split gates (rejected: expanding `coverage.toml` only with no external CLI; adding `snek tv` without expanding `rattle2` coverage; adding ephemeral Wave 1 crates right before `retire-wave1` deletes them).
- ✅ Keep `tv` out of `snek`'s `default` features so [`snek/release.sh:22`](/snek/release.sh#L22) and Nix release packages do not ship `mir2llvm-tv` until binary-size overhead is checked; enable `--features tv` explicitly in dev/CI commands and require external `z3`/`bitwuzla` on `PATH` rather than bundling solvers.

Implementation steps:

1. **Add `snek tv` subcommand ([`snek/Cargo.toml`](/snek/Cargo.toml), [`snek/src/main.rs`](/snek/src/main.rs), `snek/src/tv.rs`):**
   - Add `tv = ["llvm", "dep:mir2llvm-tv"]` to [`snek/Cargo.toml`](/snek/Cargo.toml) (kept **out** of `default` so `snek/release.sh` and `nix` release builds do not include it silently; add `--features tv` in dev/CI commands that invoke `snek tv`).
   - Implement `snek tv [CRATE...] [--target linux-x64|linux-arm64|wasm32] [--report FILE] [--dump-smt DIR] [--timeout SECS]`, parsing `--target` with [`Target::named`](/mir2llvm/src/target.rs#L189-L213) (matching `snek c --target` and `Target::name()`), reading each crate's `snek.toml` and verified `.rpkg.zst` (including external/graduated repo layouts using `snek`'s existing `Repo`/`Reader` package resolution).
   - Print per-crate validated/unreached/refused/timeout/failed counts and solver timing, exiting non-zero on any failure, timeout, or refusal (unless explicitly allowlisted via an optional `--coverage FILE` manifest like `mir2llvm-tv/coverage.toml`).
   - Check `z3` / `bitwuzla` availability up front and emit an actionable error message (`nix develop .#tv` or install Z3/Bitwuzla) when missing.
   - Add unit/integration tests in `snek` (`cargo test -p snek --features tv`) covering CLI dispatch, `Target::named` parsing, missing-solver refusal, and validation of a small crate (`spike`).

2. **Expand [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml) to longer-lived shipping cores:**
   - Run `mir2llvm-tv` across `flate`, `kodecs_h264`, `moq_model`, `moq_route`, and `kuic_connection` on both `linux-x64` and `wasm32`.
   - Fix any legitimate missing lowering/TV rules encountered (do **not** weaken `mir2llvm-tv`'s strict allowlist or add `refused` entries for bugs; only list genuinely untranslatable exports such as 64-bit-only exports on `wasm32`, matching `boundary`'s precedent).
   - Profile walk time, unique SMT question count (after cross-crate deduplication in [`verdict::settle`](/mir2llvm-tv/src/verdict.rs#L65-L78)), and total solver CPU time per crate.

3. **CI gate tiering to keep `just ci` cheap ([`quest.toml`](/quest.toml#L705-L746), [`just/llvm.just`](/just/llvm.just)):**
   - Measure total `[tests.mir2llvm-tv]` wall and CPU time with the expanded crate set:
     - If the full expanded set completes in `<= 25s` wall / low CPU (thanks to cross-crate SMT question deduplication), keep one `[tests.mir2llvm-tv]` gate.
     - Otherwise, split cleanly into:
       - `[tests.mir2llvm-tv]` (fast gate, `<= 15s`): existing 10 crates + `flate` + `kodecs_h264`.
       - `[tests.mir2llvm-tv-heavy]` (path-scoped gate watching `mir2llvm/src/**`, `mir2llvm-tv/**`, `rattle-ir/**`, `rattle-lower/**`, and only `moq_route`/`kuic_connection`/`moq_model`'s `mir/**`): runs the remaining heavy cores without penalizing unrelated crate PRs.
   - Update [`docs/mir2llvm.md`](/docs/mir2llvm.md#each-function-against-its-mir) and [`docs/development.md`](/docs/development.md) with `snek tv` usage and updated validated crate/function counts.

## Related

- [Validate 64-bit targets, feature-gated SIMD IR, and units.rs splitting in mir2llvm-tv](/quest/m12/mir2llvm-tv-arm64-features-and-units.md) - sibling `m12` quest extending targets and `units.rs`
- [Validate C Binding (crossing.rs) and web (web.rs) export shims in mir2llvm-tv](/quest/m12/mir2llvm-tv-crossing-and-web-shims.md) - sibling `m12` quest covering `[c]` and `web` shims
- [Add two-tier differential MIR fuzzer across interpreter, mir2llvm -O0/-O3, mir2rs, and mir2llvm-tv](/quest/m12/mir2llvm-differential-fuzzer.md) - complementary differential oracle
- [Retire Wave 1 shadow ports](/quest/m14/retire-wave1/README.md) - Wave 1 crates (`moq_json`, `moq_msf`, `moq_mux_core`, `moq_jitter`, `qmux`) graduate to `moq-dev/moq` and validate there via `snek tv`

## Hosts

- linux - runs `mir2llvm-tv` (`nix develop .#tv` with Z3 and Bitwuzla) and `just ci`
