# [S] Cross-check docs/catalog.py claims against snek status and mir2llvm-tv coverage

## Goal

Stop [`docs/catalog.py`](/docs/catalog.py) from trusting prose `**Proven**` / `**Validated**` rows on faith by mechanically verifying crate standing, axiom/stand-in conditionality, and `mir2llvm-tv` coverage against `snek status --json` and [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml) in `just ci`.

Non-goals: auto-generating prose descriptions of theorems in `docs/catalog.md` (human/LLM summaries stay between `<!-- proven -->` marks) or requiring Rattle to run inside `[tests.docs]` (keep `[tests.docs]` fast and cross-platform by splitting fast static checks from the `snek status` cross-check).

## Plan

Decided 2026-12-29 (maintainer, `/quest-plan` vision/agents audit):
- ✅ Cross-check `docs/catalog.py` claims mechanically against `snek status --json` and `mir2llvm-tv/coverage.toml` so documentation cannot silently overclaim proven or validated standing (rejected: leaving `docs/catalog.py` purely prose-trusted).

Verified baseline on `main`:
- [`docs/catalog.py`](/docs/catalog.py) checks links, `.axioms` file links on `**Proven**` rows, and presence of a `**Proven**` row per translated crate, but explicitly notes *"This can't tell whether a claim is true"*: it does not check `mir2llvm-tv/coverage.toml` counts/crate lists or verify `snek status --json` standing (`proven` vs `conditional` vs `stale` vs `unproved`).

Implementation steps:

1. **Static `mir2llvm-tv/coverage.toml` & `stand-ins.axioms` verification inside [`docs/catalog.py`](/docs/catalog.py) (runs in `[tests.docs]`, `phase = "fast"`):**
   - Parse [`mir2llvm-tv/coverage.toml`](/mir2llvm-tv/coverage.toml) in `docs/catalog.py` and fail closed if any `**Validated**` row names a crate not present in `coverage.toml` or cites stale crate counts against `coverage.toml`.
   - Recognize `stand-ins.axioms` alongside `imports.axioms` / `*.verdict.axioms` so crates using `[rs.stand-ins]` cannot carry an unconditional `**Proven**` row without linking their stand-in axioms.
   - Verify `[rs]` crate `calls` / `interpreted` counts where asserted in docs or check that no `**Proven**` row covers a `skipped` or `model-only` crate without qualification.
2. **Runtime `snek status --json` cross-check (`docs/catalog.py --status FILE`):**
   - Add an optional `--status <json>` mode to [`docs/catalog.py`](/docs/catalog.py) that reads `snek status --json` output and asserts:
     - Every crate named in a `**Proven**` row has standing `proven` (or `conditional` matching its linked `.axioms` files) and never `stale`, `unknown`, `trial`, or `wrong`.
     - Every crate with `conditional` standing in `snek status --json` links the exact axiom set reported by `snek`.
   - Invoke `docs/catalog.py --check --status` inside `[tests.prove]` in [`quest.toml`](/quest.toml) (where `snek` and the proof cache are already warm) so proving hosts mechanically verify catalog accuracy without slowing `[tests.docs]` or breaking non-proving hosts.
3. **Verification (proven vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged.
   - **Tested only:** Extend [`docs/catalog_test.py`](/docs/catalog_test.py) with negative controls (stale/unproved status JSON, unlinked conditional axiom, `**Validated**` row for a crate absent from `coverage.toml`, stale `stand-ins.axioms`) and run `just ci`.

## Related

- [Require stand-ins.axioms, conditional standing, and model-only guards for rs.stand-ins](/quest/m12/stand-ins-axioms-and-model-only-guards.md) - introduces `stand-ins.axioms` and `conditional` Rust translation standing
- [Expand mir2llvm-tv gate to all permanent crates with fail-closed coverage](/quest/m12/full-corpus-mir2llvm-tv-gate.md) - expands `mir2llvm-tv/coverage.toml`

## Hosts

- linux - runs `docs/catalog_test.py`, `snek status --json`, and `just ci`
