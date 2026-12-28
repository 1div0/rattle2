# [S] Native ARM64 corpus and sandbox helpers

## Goal

Make `just mir2rs-corpus` (and the other [`rattle/steps.py`](/rattle/steps.py) helper callers: [`rattle/first_programs.sh`](/rattle/first_programs.sh) and [`rattle/corpus/third_party.sh`](/rattle/corpus/third_party.sh)) run with native host-architecture helpers on `aarch64-linux` by reusing the stdlib bundle's attested native `mirtext`, `join`, and `interpret` binaries and compiling `random_program` natively through `mir2llvm`, while failing loudly on host-architecture mismatches.

Non-goals: adding an ARM64 backend to Rattle's `compiler/backend`, rebuilding or re-pinning the `aarch64-linux` stdlib tarball to pre-bundle `random_program`, or porting `bwrap` corpus sandboxing to macOS.

## Plan

Decided 2026-12-28 (triage):
- ✅ Reuse the pinned stdlib bundle's attested native `/stdlib/{mirtext,interpret,join}` helpers on non-`x86_64` hosts and compile `random_program` natively on the host side via `mir2llvm`'s hosted builder outside `bwrap` (rejected: fail-fast `x86_64`-only refusal, which drops `m19` ARM64 peer parity; rejected: pre-bundling `random_program` into the `aarch64-linux` stdlib tarball, which requires rebuilding and re-pinning the tarball for a corpus-only test generator).

Implementation steps:

- **Reuse native `/stdlib/` helpers on non-`x86_64` hosts:**
  - The pinned `aarch64-linux` stdlib bundle already ships attested native `mirtext`, `interpret`, `lines`, `join`, and `hosted_mir` binaries (`helpers.sha256`; see [`snek/src/repo.rs`](/snek/src/repo.rs#L978-L1040), [`snek/src/plan.rs`](/snek/src/plan.rs#L1920-L1936), and [`docs/proving.md`](/docs/proving.md#the-arm64-bundle)), and [`rattle/sandbox.sh`](/rattle/sandbox.sh#L33) already bind-mounts `$STDLIB` read-only at `/stdlib`.
  - In `make_on_compiler` ([`rattle/steps.py`](/rattle/steps.py#L258-L277)), instead of calling `rattle build` (which only emits x86-64 ELFs) on non-`x86_64` hosts, copy the attested native `/stdlib/{mirtext,interpret,join}` binary into `/proofs/<name>` after checking that it exists and matches the host architecture, so [`rattle/corpus.py`](/rattle/corpus.py#L77-L83), [`rattle/first_programs.sh`](/rattle/first_programs.sh#L18), and [`rattle/corpus/third_party.sh`](/rattle/corpus/third_party.sh#L27) all receive native helpers.
- **Compile `random_program` natively on ARM64 via `mir2llvm` on the host side:**
  - Because [`rattle/corpus.py`](/rattle/corpus.py#L77-L83) runs `steps.py` inside `bwrap` ([`rattle/sandbox.sh`](/rattle/sandbox.sh#L74-L86)) without LLVM/`clang`, `random_program` (`tests/random/src/main.rt`, deps `core,access,std`) cannot invoke `clang`/`llc` inside the sandbox.
  - On non-`x86_64` hosts, emit `random_program`'s MIR package inside the sandbox via `/stdlib/rattle mir` + `/stdlib/join` + `/stdlib/mirtext`, then compile it natively to `.tmp/proofs/random_program` on the host side via `snek`/`mir2llvm`'s hosted builder ([`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L1-L7)) before [`rattle/corpus/answers.py`](/rattle/corpus/answers.py#L233-L234) and [`rattle/corpus/answers.py`](/rattle/corpus/answers.py#L331) run.
  - Verify `tests/random` only uses syscalls supported by [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c), failing loudly if any syscall is unsupported.
- **Fail loud on architecture mismatch & verify:**
  - Guard `make_on_compiler` and `make_random_program` in [`rattle/steps.py`](/rattle/steps.py#L258-L284) so `rattle build` is never invoked for host-executed helpers on non-`x86_64` hosts.
  - Add an ELF machine/architecture check before executing `/proofs/join`, `/proofs/mirtext`, and `/proofs/random_program` in [`rattle/corpus/answers.py`](/rattle/corpus/answers.py#L233-L234) and [`rattle/corpus/answers.py`](/rattle/corpus/answers.py#L331) so stale or wrong-arch binaries in `.tmp/proofs/` fail with a clear diagnostic rather than `Exec format error`.
  - **Proven vs tested:** Rattle's MIR proofs are unchanged; the prebuilt `/stdlib/` helpers, `mir2llvm`-compiled `random_program`, and corpus harness are **tested only**.
  - Verify a bounded `just mir2rs-corpus` run ([`just/test.just`](/just/test.just#L69-L70)) and `just first-programs` on `aarch64-linux` (`azure-arm`), confirm no regression on `x86_64-linux`, and verify the ELF arch check rejects a mismatched binary.

## Closes

- https://github.com/kixel-ai/rattle2/issues/602

## Hosts

- linux
- aarch64 - verifies bounded `just mir2rs-corpus` and native helper execution on `azure-arm`
- x86_64 - confirms no regression on the native `rattle build` path
