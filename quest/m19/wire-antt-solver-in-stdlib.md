# [S] Wire antt/lib/solver into snek stdlib bundle after kixel-ai/rattle#89

## Goal

Once [`kixel-ai/rattle#89`](https://github.com/kixel-ai/rattle/issues/89) mounts `//antt:solver` in `rattle/antt/BUILD.bazel` and `//bazel:logic`, wire `"antt:solver": "antt/lib/solver"` into [`rattle/steps.py`](/rattle/steps.py), bump the pinned `kixel-ai/rattle` commit in [`snek.toml`](/snek.toml), rebuild and upload the per-arch `stdlib` bundles, verify `snek lookup` indexes `solver.*`, add a proof smoke test using zero-axiom `solver.Ring` / `solver.Linarith`, and update [`.agents/skills/antt/SKILL.md`](/.agents/skills/antt/SKILL.md) to document `solver` as live.

Non-goals: mounting `//antt:reals_classical` (classical axioms stay out of `snek`'s default logic), modifying `stated_logic` or `compiler_hashes`, or rewriting existing crate proofs to use `solver`.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Keep `//antt:solver` wiring in `kixel-ai/rattle`'s `//bazel:logic` first ([`kixel-ai/rattle#89`](https://github.com/kixel-ai/rattle/issues/89)) rather than diverging `snek`'s `rattle/steps.py` from upstream Bazel logic, then consume it here via a dedicated `m19` quest (rejected: mounting `solver` only in `rattle/steps.py` outside `kixel-ai/rattle`'s `bazel/BUILD.bazel`).

1. **Wire `solver` in `rattle/steps.py` and bump pin:**
   - Add `"antt:solver": "antt/lib/solver"` to `places` in [`rattle/steps.py`](/rattle/steps.py#L204) so `libraries("logic")` resolves `"//antt:solver": "solver"` from `bazel/BUILD.bazel` cleanly.
   - Bump `[rattle].commit` in [`snek.toml`](/snek.toml) to a `kixel-ai/rattle` commit containing [`kixel-ai/rattle#89`](https://github.com/kixel-ai/rattle/issues/89) (note: if `kixel-ai/rattle#56` is already an ancestor of that commit and [`/quest/m21/lower-relaxed-atomics-and-fences.md`](/quest/m21/lower-relaxed-atomics-and-fences.md) has not yet landed, coordinate or land `lower-relaxed-atomics-and-fences.md` first).
   - Rebuild and upload the `x86_64-linux`, `aarch64-linux`, and `aarch64-darwin` `stdlib` bundles, confirming `checked_logic` includes `solver` with zero axioms.

2. **Verify `solver` end-to-end and update skills:**
   - Verify `snek lookup ring` / `snek lookup linarith` returns `from solver.Ring use ...` and `from solver.Linarith use ...` automatically via `logic.hashes`.
   - Add a small regression proof test (e.g. in `rattle/test.sh` or a tiny test fixture) proving a polynomial/linear arithmetic goal with zero-axiom `solver.Ring` / `solver.Linarith`, confirming `just prove` succeeds with zero axioms.
   - Update [`.agents/skills/antt/SKILL.md`](/.agents/skills/antt/SKILL.md) and [`.agents/skills/rattle/references/lemmas.md`](/.agents/skills/rattle/references/lemmas.md) to remove the "not yet mounted" caveat and provide copyable `solver` import examples.
   - Run `just mir --upload` for affected programs and `just ci` on `x86_64-linux` and `aarch64-linux`.
   - **Proven vs tested:** `solver` proofs checked inside `checked_logic` and the smoke-test crate are **proven** by Rattle/AnTT with zero axioms on 64-bit MIR; bundle construction, `snek lookup`, and `just ci` are **tested only**.

## Waiting

- kixel-ai/rattle: mount `//antt:solver` in `rattle/antt/BUILD.bazel` and `//bazel:logic` ([`kixel-ai/rattle#89`](https://github.com/kixel-ai/rattle/issues/89)) on `kixel-ai/rattle` `main`. Check `gh issue view 89 --repo kixel-ai/rattle --json state` and confirm `"//antt:solver"` appears in `rattle/bazel/BUILD.bazel` on `main`.

## Related

- [Update Rattle/AnTT skills and GUIDE with undocumented features and add snek lookup --rulesets](/quest/m9/llm-skills-guide-and-lookup-rulesets.md) - fixes the premature `$A/lib/solver` pointer until this quest lands
- [Decouple non-semantic host pins and interpreter inputs from mir/sources.sha256](/quest/m9/decouple-sources-sha256-churn.md) - reduces `mir/sources.sha256` churn across host bundle rebuilds
- [`kixel-ai/rattle#89`](https://github.com/kixel-ai/rattle/issues/89) - upstream issue mounting `//antt:solver` in `//bazel:logic`

## Hosts

- linux
- macos - builds/uploads the `aarch64-darwin` `stdlib` bundle
- x86_64 - builds/uploads x86-64 `stdlib` bundle and runs `just ci`
- aarch64 - builds/uploads ARM64 `stdlib` bundle and runs `just ci`
