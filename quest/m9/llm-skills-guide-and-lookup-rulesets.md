# [S] Update Rattle/AnTT skills and GUIDE with undocumented features and add snek lookup --rulesets

## Goal

Equip LLM agents across `snek`, `moq`, `kodecs`, and `klaw` with the ~20 high-leverage Rattle and AnTT features already working in pinned `02de178b` by updating [`.agents/skills/rattle/`](/.agents/skills/rattle/SKILL.md), [`.agents/skills/antt/SKILL.md`](/.agents/skills/antt/SKILL.md), and [`rattle/GUIDE.md`](/rattle/GUIDE.md), fixing the broken `$A/lib/solver` pointer in `antt/SKILL.md`, and adding `snek lookup --rulesets` in [`snek/src/lookup.rs`](/snek/src/lookup.rs).

Non-goals: documenting unmerged fork features as shipped, adding features that require `//antt:solver` before [`kixel-ai/rattle#89`](https://github.com/kixel-ai/rattle/issues/89) lands, or bloating `SKILL.md` beyond scannable reference tables (put deep API/lemma tables in `references/`).

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Explicitly approved editing `.agents/skills/rattle/` and `.agents/skills/antt/` alongside `rattle/GUIDE.md` and adding `snek lookup --rulesets` (rejected: leaving `.agents/skills/` untouched with a broken `$A/lib/solver` pointer and ~20 undocumented working features).
- ✅ Document `tools/stack-depth` and `tools/tracer` (native x86-64 only, with caveats) in `references/features.md` while deferring their `snek` CLI integration until [`/quest/m16/native-quic-relay.md`](/quest/m16/native-quic-relay.md) resumes (rejected: adding a premature `m16` `stack-depth` spike now).

1. **Update [`.agents/skills/rattle/references/features.md`](/.agents/skills/rattle/references/features.md), [`SKILL.md`](/.agents/skills/rattle/SKILL.md), and [`rattle/GUIDE.md`](/rattle/GUIDE.md):**
   - **Language & FFI:** `do { ... } finally { ... }` (lowers cleanly through `mir2rs`, `mir2llvm`, and `mir2llvm-tv`; ideal for linear cleanup across `?`/`return`/`break`), `impl !Send`/`!Sync`/`!Unpin` (extracted by `mirtext` for `snek-ffi`), existential `dyn` opening (no object-safety restriction: `dyn Clone`, `dyn PartialEq`, `final` and `Self`-taking/returning methods; `async fn` on `dyn` refused), `#[derive_where(...)]` on all 9 derivable traits + `#[macro_derive(attributes(...))]` / `derive()` rules, layout/codegen attributes (`#[repr(align(N))]` up to 4096, `#[repr(C)]`, `#[repr(transparent)]`, `#[repr(u8..i64)]`, `#[cold]`/`#[inline(always)]` on closures), nested `#![dialect(Rattle)]`, `#[unsafe(defines(...))]` and `IsVerifiedBeside`.
   - **Contracts, models & prover hooks:** `impl Model` (`ghost facts` + `X-facts-by_hand`/`by_decoding`, `NAME-fields` enabling `#[derive(PartialEq, Ord, Hash)]` on modeled types, `ghost given`/`ghost any`, `X-first_value`, `ExactClone`, derived `Debug::shows` and `Default::is_default`), `NAME-short_slices`, standalone `f-CALL-ghosts` (sees generic/lifetime params), `f-loop-i-bound`, `X-size-settled`, `needs.f-at-GOAL`, `ForTests.antt`, `Guarantee.antt` (`main-guarantee` checked by `refl`), `prove!` with `io.old`/`io.now`, hybrid starred-clause proofs (`f-CALL*-rest` / `RestAfterCall`), `spec defaults`, multi-triple `spec { λ run. ... }` (`×`), `bounds-end`/`bounds-panic`, `CallsEnd`/`CallsNeverPanic`/`DropEnds`/`DropNeverPanics`, `step-fn-is_total`/`the-fn`, higher-order closure contracts (`F-Fn.{pre,post,call-allows}`, `requires { ⊤ }` opt-out, `after.x`/`keeps-x`, `result-Trait`), and universe polymorphism (`<level l, level m>`, `Fn<m>`).
   - **Stdlib & tools:** `alloc::Gap<T, A>`, `slice::{copy_run, fill_bytes, fill_copies, sort::{sort_stably, spare_len, sort_heap}}`, `Instant::try_now`, `env::{try_args, var_bytes}`, `RattleReordering`, `tools/float-constants` (for `wasm32` polynomial fitting beside `#608`), and x86-64 native-only `tools/stack-depth` and `tools/tracer` (with exact caveats: `baseline = True`, refuses `with_witness`).

2. **Update [`.agents/skills/rattle/references/lemmas.md`](/.agents/skills/rattle/references/lemmas.md) and [`.agents/skills/antt/SKILL.md`](/.agents/skills/antt/SKILL.md):**
   - Add the 10+ already-mounted stdlib rulesets (`joining`, `growing`, `removing`, `deduplicating`, `zeroing` from `Rattle.alloc.specs.Lemmas.Rules`; `bytes` from `Rattle.std.specs.Lemmas.Streams`; `running` from `Rattle.core.specs.Lemmas.Traits.Iterator`; `more` from `Rattle.core.specs.Lemmas.Numbers.Integers.Digits`; `with_exact_clones` from `Rattle.core.specs.Lemmas.Auto`; `in_core`/`in_alloc`/`in_std`) and lemma libraries (`Listing`, `StreamsKnown`, `Distinct`/`Hashed`/`Ordered`/`BTree`, `Decimal`/`Net`, `Promises`).
   - Document already-mounted `native.Bool.eq_of_all_below` (1-`refl` exhaustive LUT proofs), `native.{Int,Rat,Fin,Gcd}`, `RattleFloats.Tracking` (symbolic error-cancellation / double-double verifier) + `RattleFloats.Solve.{Rat,Real}` (`ring`/`lin` with `&`/`✕`/`multiple`/`square`), and AnTT power patterns (`pattern abbrev`, `do` + `(← e)`, `pub unfolding K = (...)`, `pub instances`/`let instance`, anonymous structural records + `open`, `assumption L`, `search (L, arith)` with `depth`/`fits`/`parts`/`steps`, `omega L`, `rw⁻¹`, iff-`simp`, `T.{set,discrete}_by_fields`, `{! grind ... !}` → `grind_qf` distillation, `May` tolerance-ε monad).
   - Fix the solver row in [`.agents/skills/antt/SKILL.md`](/.agents/skills/antt/SKILL.md#which-tactic): clarify that `$A/lib/solver` is not yet mounted in Rattle's logic (tracked in [`kixel-ai/rattle#89`](https://github.com/kixel-ai/rattle/issues/89) and [`/quest/m19/wire-antt-solver-in-stdlib.md`](/quest/m19/wire-antt-solver-in-stdlib.md)) and point to `RattleFloats.Solve.{Rat,Real}` in the meantime.
   - Verify every single module path, symbol name, and import line against the pinned `02de178b` checkout (`snek lookup` / `rg`).

3. **Add `snek lookup --rulesets` in [`snek/src/lookup.rs`](/snek/src/lookup.rs):**
   - Add `--rulesets` to `Lookup` (allowing optional `WORD...` filter instead of requiring at least one word when `--rulesets` is set) to list all importable `pub ruleset`s across mounted logic and stdlib `specs/` with their `from ... use ...` import lines and bodies.
   - Add unit tests in [`snek/src/lookup/test.rs`](/snek/src/lookup/test.rs), update `docs/proving.md` / `just/core.just` comments if helpful, run `just docs` and `just ci`.
   - **Proven vs tested:** Skill/guide updates and `snek lookup --rulesets` are **tested only** (no MIR proofs changed).

## Related

- [Wire antt/lib/solver and formatter binaries into snek stdlib bundle after kixel-ai/rattle#89](/quest/m19/wire-antt-solver-in-stdlib.md) - updates `antt/SKILL.md` once `solver` is mounted
- [`kixel-ai/rattle#89`](https://github.com/kixel-ai/rattle/issues/89) - upstream issue to mount `//antt:solver` in `//bazel:logic`
- [`kixel-ai/rattle#90`](https://github.com/kixel-ai/rattle/issues/90) - upstream issue to expose AnTT `report`/`info` for Rattle crate `proofs/`

## Hosts

- linux
- macos
