# [S] Harden docs/catalog.py axiom enforcement and move catalog out of README.md

## Goal

Close the silent bypasses in [`docs/catalog.py`](/docs/catalog.py) so `--check` genuinely enforces `AGENTS.md`'s truth-in-proving rules across all axiom-taking and indexed crates, move the 46 KB generated proven-claims table out of root [`README.md`](/README.md) into `docs/catalog.md` so `README.md` stays concise (<10 KB), and fix the 4 verified stale/contradictory doc sections found in the audit.

Non-goals: rewriting individual crate READMEs beyond missing `<!-- proven -->` rows and the 4 verified contradictions, or changing Rattle's `.axioms` file format.

## Plan

Decided 2026-12-27 (maintainer, `/quest-plan`):
- ✅ Harden [`docs/catalog.py`](/docs/catalog.py) (enforce `[c.imports]`/`[c.node]`/`host` axioms, transitive `extern` tracking, zero-row README rejection, unique crate keys) AND move the 46 KB generated catalog table out of root `README.md` into `docs/catalog.md` (rejected: keeping the 46 KB table inline inside root `README.md`).

1. **Close silent bypasses in [`docs/catalog.py`](/docs/catalog.py) and [`docs/catalog_test.py`](/docs/catalog_test.py)**
   - **Require `.axioms` for `[c.imports]`, `[c.node]`, and `host` too:** [`docs/catalog.py:97-102`](/docs/catalog.py#L97-L102) currently only checks `"foreign" in tomllib.loads(snek.toml)` (2 of 14 axiom-taking crates), silently allowing `.axioms` to be omitted on all 12 `[c.imports]` crates (`boundary_c`, `boundary_py`, `moq_wire_py`, `moq_wire_node`, etc.). Check `[foreign]`, `[c.imports]`, `[c.node]`, and `host` tables consistently.
   - **Propagate axioms transitively & detect unattested `extern`:** walk `deps`/`program-deps` in `snek.toml` so crates depending on `extern`-declaring helper crates (`c_abi`, `cpython_bytes`, `native_kuic_provider`, `*_raw`) inherit their axiom requirements rather than relying on incidental backtick mentions; fail if any crate declaring `extern` in `.rt` lacks a direct or transitive `.axioms` file in its proof chain.
   - **Reject zero-row crate READMEs & tighten crate attribution:** fail `--check` on any `rattle/*/README.md` that has zero `<!-- proven -->` rows (add accurate `<!-- proven -->` rows to [`rattle/kuic_keys/README.md`](/rattle/kuic_keys/README.md), [`rattle/kuic_packets_in/README.md`](/rattle/kuic_packets_in/README.md), and [`rattle/paths/README.md`](/rattle/paths/README.md); also fix [`rattle/lockdown/README.md`](/rattle/lockdown/README.md) lines 3–6 to match its body table; if [`rattle/stdlib32/README.md`](/rattle/stdlib32/README.md) is still in tree when this lands before `delete-concluded-spikes-and-dead-drag.md`, either add a `**Tested**` summary row noting the failed 32-bit stdlib spike or exempt `skipped` crates that have no `mir/rpkg.sha256` until deleted). Key `self.crates` by relative path (or assert unique basenames at [`catalog.py:80-81`](/docs/catalog.py#L80-L81)) and stop crediting crates mentioned only in a `**Tested**` caveat inside a `**Proven**` row ([`catalog.py:143`](/docs/catalog.py#L143)).
   - Add regression tests in [`docs/catalog_test.py`](/docs/catalog_test.py) covering `[c.imports]` missing axioms, transitive `extern` without axioms, zero-row crate READMEs, and duplicate basenames.

2. **Move the generated catalog table to `docs/catalog.md`**
   - Update [`docs/catalog.py`](/docs/catalog.py) so `just docs` writes the full `<!-- catalog -->` table into `docs/catalog.md` while keeping the concise overview, quickstart, `<!-- index -->`, and a prominent link to `docs/catalog.md` in root [`README.md`](/README.md) (<10 KB).
   - Update [`AGENTS.md`](/AGENTS.md) and [`quest.toml`](/quest.toml) comments that say `just docs` writes the table into `README.md`.

3. **Fix the 4 verified stale/contradictory doc sections**
   - [`docs/proving.md`](/docs/proving.md) lines 255–267: rewrite or remove `## Why we don't fork Rattle` (directly contradicts [`AGENTS.md`](/AGENTS.md) line 9 and [`quest/m19/README.md`](/quest/m19/README.md)) and update [`quest/README.md`](/quest/README.md) line 14's link to it.
   - [`docs/mir2llvm.md`](/docs/mir2llvm.md) line 334: fix *"Only tests cover the runtime and the helpers for 128-bit numbers and `roundeven`"* to match lines `7,253` (`rattle/mir2llvm_wide` is proven for integer div/rem and termination/panic-freedom, with float conversions and `roundeven` tested).
   - [`rattle/c_abi/README.md`](/rattle/c_abi/README.md) line 7: update *"but iPhones and ARM64 Windows"* to reflect physical iPhone 12 ARM64 verification (`#503`, [`docs/mir2llvm.md`](/docs/mir2llvm.md) lines 29, 258).
   - [`rattle/native_ffi/README.md`](/rattle/native_ffi/README.md) line 79: update *"It has no Initial keys, no Retry, no key update and no session tickets"* to match lines `16,30` (`native_kuic_provider` added Initial keys, Retry, and key updates).

4. **Verification (proven vs tested)**
   - **Proven:** nothing new (documentation and catalog checker only).
   - **Tested only:** run `just docs`, `python3 docs/catalog.py --check`, `python3 docs/catalog_test.py`, and `just ci`.

## Hosts

- linux - runs `just docs` and `just ci` (or any host with Python 3.11+ inside `nix develop`)

## Related

- [Delete concluded spikes, fallible_collections, and stale cache/JS drag](/quest/m9/delete-concluded-spikes-and-dead-drag.md) - removes `rattle/stdlib32/README.md`
- [Stop committing large generated FFI glue crates](/quest/m13/stop-committing-generated-ffi-glue.md) - preserves committed `imports.axioms` for generated FFI crates
