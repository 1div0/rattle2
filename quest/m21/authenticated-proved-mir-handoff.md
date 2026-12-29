# [M] Consume authenticated MirFile header and conditional verdict --mir from kixel-ai/rattle

## Goal

Update [`rattle/mirtext`](/rattle/mirtext/src/main.rt), [`rattle/hosted`](/rattle/hosted/src/main.rt), [`rattle/corpus/join`](/rattle/corpus/join/src/main.rt), [`rattle-ir`](/rattle-ir/src/pkg.rs), [`snek`](/snek) (`plan.rs`, `hosted_llvm.rs`, `ledger.rs`, and proven `snek_ledger`/`snek_plan`/`snek_runner`), and [`mir2llvm`](/mir2llvm) to parse and enforce `kixel-ai/rattle`'s authenticated `MirFile` header (`ProvedMir`/`ConditionalMir`/`UnprovedMir`), refuse `UnprovedMir` on proved builds, consume `rattle verdict --mir` for conditional FFI/`asm fn` programs without requiring an x86-64 `--image`, and handle upstream `--unproved` CLI flags when bumping `[rattle].commit`.

Non-goals: implementing the upstream `MirFile` header or conditional `verdict --mir` inside `kixel-ai/rattle` (tracked in [`kixel-ai/rattle#88`](https://github.com/kixel-ai/rattle/pull/88)), consuming MIR optimization metadata (`noalias`/`inbounds`/scalarization, tracked in [`/quest/m21/mir2llvm-consume-mir-opt-metadata.md`](/quest/m21/mir2llvm-consume-mir-opt-metadata.md)), or claiming Rattle MIR proofs over unproved tools (`mirtext`, `hosted`, `corpus/join`) or `mir2llvm` lowering.

## Plan

Decided 2026-12-28 (maintainer, `/quest-import` for [`#658`](https://github.com/kixel-ai/snek/issues/658)):
- ✅ Plan as a `[M]` `Waiting` quest in `quest/m21/` blocked on `kixel-ai/rattle#88`'s implementation landing, accurately scoping binary `MirFile` readers/writers (`rattle/mirtext`, `rattle/hosted`, `rattle/corpus/join`) plus `rattle-ir`, `snek`, proven `snek_ledger`/`snek_plan`/`snek_runner`, and `mir2llvm`, and flagging the verified `rattle bodies --unproved` vs proven `snek_ledger` conflict for `kixel-ai/rattle#88` (rejected: closing #658 as unready; folding into `mir2llvm-consume-mir-opt-metadata.md`).

Verified baseline and critical conflict to check when `Waiting` clears:
- **Where binary `MirFile` is read/written:** Binary `MirFile` parsing lives in [`rattle/mirtext/src/main.rt`](/rattle/mirtext/src/main.rt#L25-L60), [`rattle/hosted/src/main.rt`](/rattle/hosted/src/main.rt#L24-L54), and [`rattle/corpus/join/src/main.rt`](/rattle/corpus/join/src/main.rt#L18-L45) — **not** directly in `mir2llvm` (`rattle-ir/src/pkg.rs` and `rattle-ir/src/pkg/hosted.rs` read JSON produced by `mirtext` and `rattle/hosted`).
- **Critical `rattle bodies --unproved` vs proven `snek_ledger` conflict:** [`rattle/snek_ledger/src/command.rt`](/rattle/snek_ledger/src/command.rt#L43-L68) (`proves()`, `is_known()`) and [`snek/src/ledger.rs`](/snek/src/ledger.rs#L440-L490) (`OPTIONS`, `check_proof()`) treat `rattle bodies` **without** `--unproved` as a proof step and reject any unknown flag, while [`rattle/snek_plan/src/steps.rt`](/rattle/snek_plan/src/steps.rt#L251-L263) and [`snek/src/plan.rs`](/snek/src/plan.rs#L1062-L1072) emit `rattle bodies` for every proved crate (verifying `.rtb` later inside `rattle verdict`).
  - When `kixel-ai/rattle#88`'s implementation lands, check whether `rattle bodies` requires `--unproved`:
    - **Preferred:** `kixel-ai/rattle#88` keeps `rattle bodies` free of `--unproved` (since `.rtb` is an intermediate artifact verified by `rattle verdict`, unlike `rattle mir` or `rattle object`).
    - **Otherwise:** update [`rattle/snek_ledger/src/command.rt`](/rattle/snek_ledger/src/command.rt), its AnTT specs/proofs (`rattle/snek_ledger/specs/Commands.antt`, `proofs/Commands.antt`), [`snek/src/ledger.rs`](/snek/src/ledger.rs), [`rattle/snek_plan/src/steps.rt`](/rattle/snek_plan/src/steps.rt), and [`snek/src/plan.rs`](/snek/src/plan.rs) to allow `--unproved` **strictly** on `bodies` and **never** on `interface`, `contracts`, `theorem`, `typing`, or `verdict`.

Implementation steps once `Waiting` clears (coordinate any `[rattle].commit` pin bump in [`snek.toml`](/snek.toml) and per-arch `stdlib` bundle rebuild with [`/quest/m21/lower-relaxed-atomics-and-fences.md`](/quest/m21/lower-relaxed-atomics-and-fences.md), [`/quest/m21/mir2llvm-consume-mir-opt-metadata.md`](/quest/m21/mir2llvm-consume-mir-opt-metadata.md), and [`/quest/m21/snek-opt-in-x64-hosted-runner.md`](/quest/m21/snek-opt-in-x64-hosted-runner.md) — if `kixel-ai/rattle#56` is already an ancestor of the bumped commit, land `lower-relaxed-atomics-and-fences.md` first):

1. **Binary `MirFile` header support in unproved tools ([`rattle/mirtext`](/rattle/mirtext/src/main.rt), [`rattle/hosted`](/rattle/hosted/src/main.rt), [`rattle/corpus/join`](/rattle/corpus/join/src/main.rt)):**
   - Update `rattle/mirtext/src/main.rt` to split and validate `kixel-ai/rattle`'s `file_header::Header` (`ProvedMir`, `ConditionalMir`, `UnprovedMir`) before decoding `MirFile`, propagate the exact provenance kind (plus conditional axiom metadata if present) into the emitted `mirtext` JSON, and refuse unknown/corrupt headers loudly.
   - Update `rattle/hosted/src/main.rt` to parse the `MirFile` header (accepting `UnprovedMir` as well as proved/conditional inputs for hosted compiler/helper packages) and record provenance explicitly in hosted JSON.
   - Update `rattle/corpus/join/src/main.rt` to write the `UnprovedMir` header on joined `.whole` files so `mirtext` and `hosted_mir` never confuse an unproved join with `ProvedMir`.
   - Update [`rattle/hosted/pack.py`](/rattle/hosted/pack.py) and [`rattle/hosted/compiler.py`](/rattle/hosted/compiler.py) (plus [`snek/src/sandbox/tool.rs`](/snek/src/sandbox/tool.rs)) for any new `--unproved` flags on `rattle mir` / `rattle bodies` / `rattle object`.

2. **Schema & enforcement in [`rattle-ir`](/rattle-ir/src/pkg.rs) and [`mir2llvm`](/mir2llvm):**
   - Bump `SCHEMA_VERSION` (or decode the exact provenance field cleanly according to `rattle-ir/src/pkg.rs`'s strict versioning rule) so `Package` and `pkg::program` surface the `MirFile` provenance (`ProvedMir` / `ConditionalMir` / `UnprovedMir`) and refuse missing/unknown provenance values.
   - Enforce in `mir2llvm` / `snek/src/hosted_llvm.rs` that proved builds (`proven = true`, enabling `mir2llvm::Facts::ALL`) **refuse** `UnprovedMir` loudly, and never enable proved-only assumptions on unproved MIR.

3. **Conditional `verdict --mir` without x86-64 `--image` and `--unproved` CLI flags ([`snek/src/plan.rs`](/snek/src/plan.rs), [`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs), proven `snek_ledger` / `snek_plan` / `snek_builds` / `snek_runner`):**
   - Update [`snek/src/plan.rs`](/snek/src/plan.rs) (`hosted_linked` at [`L1254-L1333`](/snek/src/plan.rs#L1254-L1333), `hosted_package` at [`L1864-L1904`](/snek/src/plan.rs#L1864-L1904), `verdict` at [`L1196-L1233`](/snek/src/plan.rs#L1196-L1233), `object` at [`L1401-L1429`](/snek/src/plan.rs#L1401-L1429)) to:
     - Pass `--unproved` on `rattle object` (and `rattle mir`/`bodies` if required by upstream) and update [`rattle/snek_builds/src/foreign.rt`](/rattle/snek_builds/src/foreign.rt#L41-L55) to match.
     - Use conditional `rattle verdict --mir` (with `--axiom`, without requiring an x86-64 `--image`) for conditional FFI/`asm fn` programs (`HostedLinked`, including `snek_runner` on ARM64/macOS) so `hosted_llvm::check_proven` ([`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L276-L291)) verifies conditional verdicts against joined bodies instead of dropping to `Claim::Unproved` without a verdict.
   - Update [`rattle/snek_ledger`](/rattle/snek_ledger), [`rattle/snek_plan`](/rattle/snek_plan), [`rattle/snek_builds`](/rattle/snek_builds), and [`rattle/snek_runner`](/rattle/snek_runner) (re-proving all modified Rattle crates and keeping `snek/src/plan.rs` and `snek/src/ledger.rs` in lockstep).

4. **Verification (proven vs tested):**
   - **Proven (64-bit Rattle MIR):** re-proved `rattle/snek_ledger`, `rattle/snek_plan`, `rattle/snek_builds`, and `rattle/snek_runner` (conditional on its 6 C axioms in `rattle/snek_runner/snek_runner.verdict.axioms`) via `just prove` / `just mir --upload`.
   - **Tested only:** unproved tools (`rattle/mirtext`, `rattle/hosted`, `rattle/corpus/join`), `rattle-ir`, `mir2llvm`, and `snek` Rust code:
     - Positive and negative tests verifying `ProvedMir`, `ConditionalMir`, and `UnprovedMir` header round-tripping through `join`/`mirtext`/`hosted_mir`/`rattle-ir`.
     - Explicit refusal tests proving `UnprovedMir` is rejected on proved builds and that forged/unknown headers fail closed.
     - End-to-end conditional FFI/`asm fn` `rattle verdict --mir` test on Linux `x86_64` and `aarch64` without `--image`, plus `rattle/test_runner.sh` and full `just ci`.

## Waiting

- kixel-ai/rattle: https://github.com/kixel-ai/rattle/pull/88 (authenticated-proved-mir-export quest) must land its implementation PR in kixel-ai/rattle; verify by checking merged PRs on kixel-ai/rattle for MirFile file_header::Header (ProvedMir/ConditionalMir/UnprovedMir) and conditional verdict --mir without --image.

## Closes

- https://github.com/kixel-ai/snek/issues/658

## Related

- [Consume proved kixel-ai/rattle MIR optimization metadata in mir2llvm](/quest/m21/mir2llvm-consume-mir-opt-metadata.md) - sibling `MirFile` / `mirtext` / `rattle-ir` metadata consumer
- [Lower Order::Relaxed and ordered fences in mir2llvm, mir2rs, and mir2llvm-tv](/quest/m21/lower-relaxed-atomics-and-fences.md) - coordinate pin bump if `kixel-ai/rattle#56` is an ancestor
- [Add explicit opt-in x86-64 snek hosted-LLVM runner](/quest/m21/snek-opt-in-x64-hosted-runner.md) - shares `snek/src/hosted_llvm.rs` (`check_proven`) and `snek/src/plan.rs` (`hosted_package`)

## Hosts

- linux
- x86_64 - proves `snek_ledger`/`snek_plan`/`snek_builds`/`snek_runner`, rebuilds `x86_64` `stdlib` bundle if bumping pin, and runs `just ci`
- aarch64 - verifies conditional `verdict --mir` without `--image` on ARM64 hosted runner and runs `just ci`
