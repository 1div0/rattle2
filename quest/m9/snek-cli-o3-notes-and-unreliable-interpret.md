# [S] Wire Rattle -O3 --notes/--no-fallback and unreliable interpreter mode in snek

## Goal

Expose Rattle's `-O3` diagnostic flags (`--notes` and `--no-fallback`) in `snek prove --o3` and `snek bench`, and add `--unreliable` (`options.is_unreliable = true`) plus configurable seed flags to [`rattle/interpret`](/rattle/interpret) so developers and agents can inspect declined `-O3` optimizations and fault-inject short IO, `EINTR`, and refused `map_pages`/`spawn` calls in Rattle's MIR interpreter without altering deterministic `cases.txt` replay.

Non-goals: adding speculative `needs_type_depth` config before a crate hits depth limits, wiring `rattle build --incremental`/`--watch` (superseded by [`kixel-ai/rattle#84`](https://github.com/kixel-ai/rattle/pull/84)), or changing the default deterministic `cases.txt` seed (`1`, `is_unreliable = false`) in [`rattle/interpret.sh`](/rattle/interpret.sh).

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Expose `--notes` and `--no-fallback` for `-O3` builds/benchmarks (closing the gap noted in [`.agents/skills/rattle/references/large.md`](/.agents/skills/rattle/references/large.md) §9) and add `--unreliable` + seed control to `rattle/interpret` (rejected: leaving `--notes` inaccessible through `snek`; adding speculative `needs_type_depth` or `--watch` plumbing with no active consumer).

1. **Wire `--notes` and `--no-fallback` for `-O3` verdicts:**
   - Add `--notes` (forwarded to `rattle verdict -O3 --notes` so declined functions are printed cleanly instead of swallowed) and `--no-fallback` (failing loudly if `-O3` falls back to dev codegen) to `snek prove --o3` and `snek bench` in [`snek/src/main.rs`](/snek/src/main.rs), [`snek/src/plan.rs`](/snek/src/plan.rs), and [`snek/src/measure.rs`](/snek/src/measure.rs).
   - Keep `verdict --mir` and `sources.sha256` completely unchanged (these flags only affect native executable compilation and benchmarking). Update `rattle/snek_plan` / `rattle/snek_builds` only if planned executable verdicts pass through `snek_runner`, preserving their proofs.

2. **Add `--unreliable` and multi-seed support to [`rattle/interpret`](/rattle/interpret):**
   - Extend [`rattle/interpret/src/main.rt`](/rattle/interpret/src/main.rt) and [`rattle/interpret/src/run.rt`](/rattle/interpret/src/run.rt) to accept optional `--unreliable` (setting `options.is_unreliable = true` on `interpreter::Options`) and explicit `--seed <u64>` (defaulting to existing positional `SEED` / `0` for backwards compatibility with [`rattle/interpret.sh`](/rattle/interpret.sh) and [`snek/src/sandbox/interpret.rs`](/snek/src/sandbox/interpret.rs)).
   - Keep [`rattle/interpret.sh`](/rattle/interpret.sh) and `snek prove --write` on deterministic seed `1` with `is_unreliable = false` so existing `mir/cases.txt` answers stay byte-identical.
   - Add a lightweight CLI/harness entry (or `snek` helper test) running a `fallible_allocations` / IO fixture under `interpret --unreliable --seed 0..N` to verify fault-injected `map_pages` refusal and short-IO paths are exercised cleanly.

3. **Tests & docs:**
   - Add unit tests in `snek` verifying `--notes` and `--no-fallback` command construction, and an integration test verifying `rattle/interpret --unreliable` triggers fault injection while default replay stays unchanged.
   - Document the new flags in [`docs/proving.md`](/docs/proving.md) and [`docs/testing.md`](/docs/testing.md).
   - **Proven vs tested:** CLI flag forwarding, `-O3` optimization notes, and interpreter fault injection are **tested only**; Rattle's 64-bit MIR proofs are unchanged.

## Related

- [Add two-tier differential MIR fuzzer across interpreter, mir2llvm -O0/-O3, mir2rs, and mir2llvm-tv](/quest/m12/mir2llvm-differential-fuzzer.md) - Tier 2 `.rt -> mirtext -> interpret` fuzzing can reuse multi-seed / `--unreliable` options
- [Spike declarative crate-graph handoff making snek_runner the single proof planner](/quest/m12/spike-snek-runner-single-planner.md) - touches `snek/src/plan.rs` and `snek_plan`

## Hosts

- linux
- x86_64 - compiles `rattle/interpret`, tests `-O3 --notes`/`--no-fallback`, and runs `just ci`
- aarch64 - verifies ARM64 `snek` tests and `just ci`
