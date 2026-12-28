# [S] Native ARM64 corpus and sandbox helpers

## Goal

Make `just mir2rs-corpus` ([`rattle/corpus.py`](/rattle/corpus.py)) and `just first-programs` ([`rattle/first_programs.sh`](/rattle/first_programs.sh)) run with native host-architecture helpers on `aarch64-linux` by reusing the stdlib bundle's source-attested native `mirtext` and `join` binaries and compiling `random_program` natively through `mir2llvm`, while failing loudly on host-architecture mismatches, stale helper sources, and x86-64-only `third_party.sh bench`.

Non-goals: adding an ARM64 backend to Rattle's `compiler/backend`, rebuilding or re-pinning the `aarch64-linux` stdlib tarball (including editing [`rattle/steps.py`](/rattle/steps.py), which would invalidate `helpers.sha256`), porting `rattle/corpus/third_party.sh bench` (`/verdicts/bench.run`, Rattle's x86-64 native binary) to ARM64, or porting `bwrap` corpus sandboxing to macOS.

## Plan

Decided 2026-12-28 (triage):
- ✅ Reuse the pinned stdlib bundle's source-attested native `/stdlib/{mirtext,join}` helpers on non-`x86_64` hosts via a separate helper wrapper script (leaving [`rattle/steps.py`](/rattle/steps.py) untouched so `helpers.sha256` stays valid for zero-LLVM ARM64 proving), and compile `random_program` natively on the host side via `mir2llvm`'s hosted builder outside `bwrap` (rejected: editing `rattle/steps.py`, which invalidates every prebuilt helper hash in `helpers.sha256`; rejected: fail-fast `x86_64`-only refusal for `mir2rs-corpus`, which drops `m19` ARM64 peer parity; rejected: pre-bundling `random_program` into the `aarch64-linux` stdlib tarball, which requires rebuilding and re-pinning the tarball for a corpus-only test generator).

Implementation steps:

- **Reuse source-attested native `/stdlib/` helpers without editing [`rattle/steps.py`](/rattle/steps.py):**
  - The pinned `aarch64-linux` stdlib bundle already ships attested native `mirtext`, `interpret`, `lines`, `join`, and `hosted_mir` binaries (`helpers.sha256`; see [`snek/src/repo.rs`](/snek/src/repo.rs#L978-L1040), [`snek/src/plan.rs`](/snek/src/plan.rs#L1920-L1936), and [`docs/proving.md`](/docs/proving.md#the-arm64-bundle)), and [`rattle/sandbox.sh`](/rattle/sandbox.sh#L33) already bind-mounts `$STDLIB` read-only at `/stdlib`.
  - Because `helper_source_hash` ([`snek/src/repo.rs`](/snek/src/repo.rs#L1088-L1154)) and [`rattle/helpers.sh`](/rattle/helpers.sh#L17) hash `rattle/steps.py` into every bundled helper's attestation, keep [`rattle/steps.py`](/rattle/steps.py) untouched.
  - Add a separate helper-staging script (e.g. `rattle/corpus/helpers.py`, modeled after [`rattle/hosted/make.py`](/rattle/hosted/make.py)) called by [`rattle/corpus.py`](/rattle/corpus.py#L77-L83) and [`rattle/first_programs.sh`](/rattle/first_programs.sh#L18). On `x86_64`, it delegates to [`rattle/steps.py`](/rattle/steps.py#L258-L284). On non-`x86_64` hosts, it copies `/stdlib/{mirtext,join}` into `/proofs/<name>` only after verifying both:
    1. the helper's entry in `/stdlib/helpers.sha256` matches the current checkout's source hash (computed identically to [`rattle/helpers.sh`](/rattle/helpers.sh) / `helper_source_hash`, failing loudly and naming the helper on a source mismatch instead of silently copying a stale binary), and
    2. the binary's ELF machine matches the host architecture.
- **Compile `random_program` natively on ARM64 via `mir2llvm` on the host side:**
  - Because [`rattle/corpus.py`](/rattle/corpus.py#L77-L83) runs inside `bwrap` ([`rattle/sandbox.sh`](/rattle/sandbox.sh#L74-L86)) without LLVM/`clang`, `random_program` (`tests/random/src/main.rt`, deps `core,access,std`) cannot invoke `clang`/`llc` inside the sandbox.
  - On non-`x86_64` hosts, have the helper-staging script emit `random_program`'s MIR package inside the sandbox via `/stdlib/rattle mir` + `/stdlib/join` + `/stdlib/mirtext`, then compile it natively to `.tmp/proofs/random_program` on the host side via `snek`/`mir2llvm`'s hosted builder ([`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L1-L7)) before [`rattle/corpus/answers.py`](/rattle/corpus/answers.py#L233-L234) and [`rattle/corpus/answers.py`](/rattle/corpus/answers.py#L331) run.
  - Verify `tests/random` only uses syscalls supported by [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c), failing loudly if any syscall is unsupported.
- **Fail loud on architecture mismatch & x86-64-only `third_party.sh bench`:**
  - In [`rattle/corpus/third_party.sh`](/rattle/corpus/third_party.sh#L25-L33), have `bench` fail loudly on non-`x86_64` hosts naming its x86-64-only `/verdicts/bench.run` requirement (rather than building helpers only to die with `Exec format error` in [`rattle/corpus/bench.py`](/rattle/corpus/bench.py#L85-L98)).
  - Add an ELF machine/architecture check before executing `/proofs/join`, `/proofs/mirtext`, and `/proofs/random_program` in [`rattle/corpus/answers.py`](/rattle/corpus/answers.py#L233-L234) and [`rattle/corpus/answers.py`](/rattle/corpus/answers.py#L331) so stale or wrong-arch binaries in `.tmp/proofs/` fail with a clear diagnostic rather than `Exec format error`.
  - **Proven vs tested:** Rattle's MIR proofs are unchanged; the prebuilt `/stdlib/` helpers, `mir2llvm`-compiled `random_program`, and corpus harness are **tested only**.
  - Verify a bounded `just mir2rs-corpus` run ([`just/test.just`](/just/test.just#L69-L70)) and `just first-programs` on `aarch64-linux` (`azure-arm`), confirm no regression on `x86_64-linux`, and verify both the ELF arch check (rejecting a mismatched binary) and the `helpers.sha256` staleness check (rejecting modified helper sources).

## Closes

- https://github.com/kixel-ai/rattle2/issues/602

## Hosts

- linux
- aarch64 - verifies bounded `just mir2rs-corpus` and `just first-programs` on `azure-arm`
- x86_64 - confirms no regression on the native `rattle build` path
