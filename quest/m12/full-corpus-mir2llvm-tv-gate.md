# [M] Expand mir2llvm-tv gate to all permanent crates with fail-closed coverage

## Goal

Stop hand-picking a small subset of crates in [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml) (currently 16/59 `[rs]` crates and 2/25 `[c]` crates): expand SMT translation validation to **every** permanent `[rs]`, `[c]`, and `[js]` crate in `snek` across `linux-x64`, `linux-arm64`, `wasm32`, and multi-CGU `units.rs`, enforce a fail-closed CI check rejecting any uncovered permanent crate, and wire `--all-targets` validation into CI/queue checks so no target or permanent crate silently skips SMT validation.

Non-goals: validating frozen shadow ports scheduled for evacuation (`moq_*` / `kuic_*` beyond those already covered in `coverage.toml`), certifying LLVM `opt`/`llc` passes (spiked separately in [`spike-llvm23-alive2-post-opt.md`](/quest/m12/spike-llvm23-alive2-post-opt.md)), or adding `QF_FP` float bit-blasting.

## Plan

Decided 2026-12-29 (maintainer, `/quest-plan` vision/agents audit):
- ✅ Expand `mir2llvm-tv` from the hand-picked 16 `[rs]` + 2 `[c]` subset to every permanent `[rs]`, `[c]`, and `[js]` crate with a fail-closed CI completeness check, and run `--all-targets` in CI/merge-queue gates rather than keeping non-x64 targets sampled to 1–5 smoke crates (rejected: leaving 43 `[rs]` and 23 `[c]` crates unvalidated in `coverage.toml` to save CPU seconds).

Verified baseline on `main`:
- [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml) currently covers 18 `rattle/` crates (`16` `[rs]`/`[js]` + `c_abi_models` + `slab_c`), leaving permanent runtime/FFI/fixture crates (`ffi_runtime`, `kept`, `lent`, `waits`, `collections`, `mir2rs_portability`, `kept_c`, `lent_c`, `boundary_c`, `boundary_py`, `slab_py`, `slab_node`, `kept_node`, `slab_kt`, `gates_kt`, `cpython_cases`, `snek_ledger`, `snek_plan`, `snek_schedule`, `snek_standing`, etc.) uncovered or only partially covered.
- [`mir2llvm-tv-arm64-features-and-units.md`](/quest/m12/mir2llvm-tv-arm64-features-and-units.md) (in flight in PR `#708`) adds all 64-bit C-library triples, `units.rs` multi-CGU validation, and `--all-targets`.

Implementation steps:

1. **Classify permanent vs frozen-shadow crates and fail closed on omissions ([`mir2llvm-tv/src/main.rs`](/mir2llvm-tv/src/main.rs), [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml)):**
   - Add an explicit fail-closed completeness check (`mir2llvm-tv --check-coverage` run in `just ci`) that scans every `rattle/**/snek.toml` defining `[rs]`, `[c]`, or `[js]`.
   - Require every crate in `snek`'s permanent toolchain/runtime/FFI/fixture set to be covered in `coverage.toml` (for both its native 64-bit targets and `wasm32` where applicable), or explicitly listed in a `refused`/`excluded` section with a concrete reason checked against `mir2llvm`'s actual refusal (failing if stale).
   - Keep frozen shadow ports explicitly separated under a `shadow-exempt` list that shrinks monotonically as shadow crates retire (refusing any new entry added to `shadow-exempt`).
2. **Add all remaining permanent `[rs]`, `[c]`, and `[js]` crates to `coverage.toml`:**
   - Add permanent runtime/fixture/FFI crates (`collections`, `kept`, `lent`, `waits`, `mir2rs_portability`, `kept_c`, `lent_c`, `boundary_c`, and every C/JNI/Python/Node permanent glue crate supported by `mir2llvm-tv`'s `crossing`/C-ABI checker; record exact refused-by-design entries for CPython/Node-API host tables where `mir2llvm-tv` lacks host-table modeling yet).
   - Fix any genuine `mir2llvm` or `mir2llvm-tv` modeling gaps exposed by the newly covered crates (with negative controls in [`mir2llvm-tv/tests/controls.rs`](/mir2llvm-tv/tests/controls.rs)).
3. **Run full `--all-targets` validation in CI without slowing the fast loop:**
   - Keep `[tests.mir2llvm-tv]` (`--fast`) quick for local iteration, and upgrade `[tests.mir2llvm-tv-heavy]` (which runs in `just ci` and the merge queue on `azure-x64`) to run `--check-coverage` + `--all-targets` in parallel across solver workers (leveraging `mir2llvm-tv`'s deduplicated query cache — 471 distinct queries across 248 configs in PR `#708`).
   - Update [`docs/mir2llvm.md`](/docs/mir2llvm.md) with the exact expanded coverage counts and trust boundary.
4. **Verification (proven vs validated vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged.
   - **SMT-validated:** Every permanent covered `[rs]`, `[c]`, and `[js]` crate's pre-`opt` LLVM IR across all 64-bit targets, `wasm32`, and multi-CGU `units.rs` splits against MIR (still pre-`opt`, operator-congruence floats).
   - **Tested only:** Coverage-completeness enforcement, negative controls confirming an uncovered permanent crate fails CI, solver orchestration, `opt`/`llc`/linkers, and `just ci`.

## Required

- [Validate 64-bit targets, feature-gated SIMD IR, and units.rs splitting in mir2llvm-tv](/quest/m12/mir2llvm-tv-arm64-features-and-units.md) - adds 64-bit C-library triples, `units.rs` multi-CGU validation, and `--all-targets` (PR `#708`)
- [Close mir2llvm-tv intrinsic target-gating, module-header, unreached-aliasing, and provenance soundness bugs](/quest/m12/harden-mir2llvm-tv-soundness.md) - fixes `Subject::of_crate` for `[c]`/`[js]` and monomorphized `unreached` keys (PR `#703`)

## Related

- [Cross-check docs/catalog.py claims against snek status and mir2llvm-tv coverage](/quest/m9/verify-catalog-with-snek-status.md) - verifies docs match `coverage.toml`

## Hosts

- linux - runs `mir2llvm-tv` (`nix develop .#tv` with Z3 and Bitwuzla) and `just ci`
