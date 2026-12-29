# [S] Wire Rattle -O3 --notes/--no-fallback and unreliable interpreter mode in snek

## Goal

Expose Rattle's native x86-64 `-O3` diagnostic flags (`--notes` and `--no-fallback`) in `snek prove --o3` and `snek bench` (failing loudly on hosted non-x86-64 backends where Rattle's `-O3` does not run), and add `--unreliable` (`options.is_unreliable = true`) plus configurable `--seed` options to [`rattle/interpret`](/rattle/interpret) (rebuilding and uploading the `aarch64-linux` bundle so ARM64 hosts stay self-contained) without altering deterministic `cases.txt` replay.

Non-goals: adding speculative `needs_type_depth` config before a crate hits depth limits, wiring `rattle build --incremental`/`--watch` (superseded by [`kixel-ai/rattle#84`](https://github.com/kixel-ai/rattle/pull/84)), or changing the default deterministic `cases.txt` seed (`1`, `is_unreliable = false`) in [`rattle/interpret.sh`](/rattle/interpret.sh).

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`, refined in PR `#660` round-1 review):
- ✅ Expose `--notes` and `--no-fallback` for x86-64 `-O3` builds/benchmarks (closing the gap noted in [`.agents/skills/rattle/references/large.md`](/.agents/skills/rattle/references/large.md) §9), refuse both loudly on hosted non-x86-64 hosts, and add `--unreliable` + seed control to `rattle/interpret` with an `aarch64-linux` bundle refresh (rejected: leaving `--notes` inaccessible through `snek`; silently ignoring `--notes`/`--no-fallback` on ARM64 hosted builds; letting ARM64 fall back to LLVM on a stale `helpers.sha256`).

1. **Wire `--notes` and `--no-fallback` across ledger, `snek prove --o3`, and `snek bench`:**
   - **Allowlist both flags in the proven ledger and Rust mirror:** add `"--notes"` and `"--no-fallback"` to `OPTIONS` in [`snek/src/ledger.rs`](/snek/src/ledger.rs) and `is_setting` / `is_known` in [`rattle/snek_ledger/src/command.rt`](/rattle/snek_ledger/src/command.rt) (updating `rattle/snek_ledger`'s specs/proofs and `rattle/snek_plan` / `rattle/snek_builds` as needed so `check_proof` accepts `-O3` verdict commands carrying them). Keep `verdict --mir` and `sources.sha256` unchanged.
   - **Forward to BOTH `rattle verdict -O3` and `rattle build --unproved -O3`:**
     - `snek prove --o3 [--notes] [--no-fallback]` forwards to `rattle verdict -O3` ([`snek/src/plan.rs`](/snek/src/plan.rs)).
     - `snek bench [--notes] [--no-fallback]` forwards to `rattle build --unproved -O3` ([`snek/src/measure.rs`](/snek/src/measure.rs), [`snek/src/plan.rs`](/snek/src/plan.rs)`::build`; `rattle build` accepts both flags in `compiler/cli/src/arguments.rt`).
   - **Ensure `--notes` always prints output (never silently suppressed by reuse or `Kind::Build`):**
     - In [`snek/src/main.rs`](/snek/src/main.rs), do not treat `Kind::Build` output as `is_known` (suppressed) when `--notes` is requested, and either force-rerun the final executable compilation step (skipping `State::Reused` for that step alone) or persist its notes output beside the step so repeated `--notes` invocations still print every declined function.
   - **Fail loud on hosted (non-x86-64) hosts:** when `self.uses_hosted()` is true (e.g. `aarch64-linux` / `aarch64-darwin`, where `prove --o3` and `bench` invoke `mir2llvm` via `hosted_build_command` instead of Rattle's x86-64 `-O3` backend), refuse `--notes` and `--no-fallback` with an explicit error stating they apply only to Rattle's x86-64 `-O3` backend.

2. **Add `--unreliable` and multi-seed support to [`rattle/interpret`](/rattle/interpret) and refresh the ARM64 bundle:**
   - Extend [`rattle/interpret/src/main.rt`](/rattle/interpret/src/main.rt) and [`rattle/interpret/src/run.rt`](/rattle/interpret/src/run.rt) to accept optional `--unreliable` (setting `options.is_unreliable = true` on `interpreter::Options`: short reads/writes, `EINTR`, refused `map_pages`/`spawn`) and explicit `--seed <u64>` (preserving positional `SEED` backwards compatibility for [`rattle/interpret.sh`](/rattle/interpret.sh) and [`snek/src/sandbox/interpret.rs`](/snek/src/sandbox/interpret.rs)).
   - Keep [`rattle/interpret.sh`](/rattle/interpret.sh) and `snek prove --write` on deterministic seed `1` with `is_unreliable = false` so existing `mir/cases.txt` answers stay byte-identical.
   - Because `snek/src/repo.rs` checks `rattle/interpret/src` against `helpers.sha256` inside the ARM64 bundle (and recompiling on mismatch would require LLVM on ARM64), rebuild and upload the `aarch64-linux` `stdlib` bundle (`rattle/packages.sh` + `rattle/stdlib.sh`) and update its hash in [`snek.toml`](/snek.toml) + affected `sources.sha256` entries so ARM64 proving stays Nix/LLVM-free.

3. **Tests & docs:**
   - Add unit tests in `snek` covering `--notes` and `--no-fallback` command construction for both `verdict -O3` and `build --unproved -O3`, cache-bypass / notes printing on repeated `--notes` runs, and hosted-host refusal on ARM64.
   - Add an integration test running a `fallible_allocations` / IO fixture under `rattle/interpret --unreliable --seed 0..N` to verify fault injection while confirming default deterministic replay is unchanged.
   - Document the flags in [`docs/proving.md`](/docs/proving.md) and [`docs/testing.md`](/docs/testing.md).
   - **Proven vs tested:** `snek_ledger` option-validation proofs remain **proven** by Rattle on 64-bit MIR; CLI flag forwarding, `-O3` notes printing, hosted refusal, interpreter fault injection, and ARM64 bundle refresh are **tested only**.

## Related

- [Add two-tier differential MIR fuzzer across interpreter, mir2llvm -O0/-O3, mir2rs, and mir2llvm-tv](/quest/m12/mir2llvm-differential-fuzzer.md) - Tier 2 `.rt -> mirtext -> interpret` fuzzing can reuse multi-seed / `--unreliable` options
- [Spike declarative crate-graph handoff making snek_runner the single proof planner](/quest/m12/spike-snek-runner-single-planner.md) - touches `snek/src/plan.rs` and `snek_plan`

## Hosts

- linux
- x86_64 - proves `snek_ledger`, compiles `rattle/interpret`, tests `-O3 --notes`/`--no-fallback`, and runs `just ci`
- aarch64 - rebuilds/uploads `aarch64-linux` `stdlib` bundle for updated `rattle/interpret`, verifies hosted-host refusal, and runs `just ci`
