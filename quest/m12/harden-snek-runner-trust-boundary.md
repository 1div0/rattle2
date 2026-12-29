# [M] Close snek_runner trust-boundary, extern-skip, and stdlib-integrity bypasses

## Goal

Eliminate four fail-open bypasses around the proven [`rattle/snek_runner`](/rattle/snek_runner) trust boundary so no crate can be silently skipped, published without a `Covers`-verified proof, checked against tampered stdlib files on disk, or downgraded via ambient environment variables:

1. **Delete `Host::without_images` silent skipping:** stop whole-repo `snek prove` / `snek prove --check` from dropping foreign-calling crates with exit `0`, and fix comment/identifier false positives in `declares_foreign`/`needs_image`.
2. **Bring `Claim::Answered` and `Claim::Tested` inside proven `Covers` checks:** require [`rattle/snek_standing`](/rattle/snek_standing) / [`rattle/snek_plan`](/rattle/snek_plan) to prove that `Print` consumed a `Covers`-verified `Claim::Proven` verdict before `keep_answers` writes `mir/rpkg.sha256`, and that `Claim::Tested` covers the library + harness.
3. **Verify unpacked `stdlib` contents and harden `toolchain::source()`:** verify a pinned `stdlib.manifest.sha256` inside the stdlib bundle on disk (in `snek_runner` and `snek cache verify`), reject symlinks in `rattle/snek_runner/src/job.rt::copy_out`, and apply the same git hardening (`-c core.hooksPath=/dev/null`, `.git/info/attributes`, `rev-parse HEAD == commit`) to `toolchain::source()` as `external::fetch()`.
4. **Replace ambient `SNEK_RUNNER` env overrides and ARM64 `[foreign]` silent downgrades with fail-closed flags:** replace `SNEK_RUNNER=rust` / arbitrary ELF paths with an explicit `--unsafe-rust-runner` bootstrap flag (isolated cache root, refuses `--write`/`--upload`, tagged unverified in text/JSON output); fail closed on ARM64 Linux `snek prove --check` for `[foreign]` programs whose foreign C/axioms cannot be linked/checked unless explicitly opted out; name unproved hosted runner outputs `snek_runner-unproved`.

Non-goals: deleting the Rust bootstrap path needed when editing the 6 `snek_runner` crates themselves, replacing `snek/src/plan.rs` with single-planner `snek_runner` (owned by [`spike-snek-runner-single-planner.md`](/quest/m12/spike-snek-runner-single-planner.md)), or changing `checked/` per-marker caching (owned by [`snek-cache-concurrency-and-pruning.md`](/quest/m9/snek-cache-concurrency-and-pruning.md)).

## Plan

Decided 2026-12-28 (afk, /quest-afk):
- ✅ Delete `Host::without_images` silent skipping completely rather than logging louder warnings, and strip comments/strings plus check leading word boundaries in `snek/src/modules.rs` (keeping `rattle/snek_standing/src/foreign.rt`'s conservative over-approximation intact, fixing only its missing leading word-boundary check in `words.rt`) (rejected: leaving `without_images` as a warning; teaching `snek_standing` a full Rust lexer).
- ✅ Keep the Rust bootstrap path behind an explicit `--unsafe-rust-runner` flag with an isolated cache root and hard refusal of `--write`/`--upload` (rather than removing the bootstrap path or leaving ambient `SNEK_RUNNER=rust` able to poison `~/.cache/snek/steps` and publish MIR).
- ✅ Verify `stdlib` contents on disk via a `stdlib.manifest.sha256` embedded in the pinned `.tar.zst` bundle (hash-verified against `snek.toml`'s stdlib digest) instead of trusting unpacked files by directory suffix `/stdlib-<hash>`.

Implementation steps:

1. **Fail closed on undeclared foreign programs and fix `extern` scanning ([`snek/src/modules.rs`](/snek/src/modules.rs), [`snek/src/main.rs`](/snek/src/main.rs), [`snek/src/cmd/prove.rs`](/snek/src/cmd/prove.rs), [`rattle/snek_standing/src/words.rt`](/rattle/snek_standing/src/words.rt)):**
   - Remove the silent drop in `Host::without_images` (`snek/src/main.rs:680-690`): when whole-repo `snek prove` / `snek prove --check` finds a non-skipped program whose sources require a foreign image (`needs_image`) and whose `snek.toml` lacks `[foreign]`, fail closed (exit `1`) naming the offending crate and source file.
   - Update `snek/src/modules.rs` (`externs`/`needs_image`/`declares_foreign`) to strip `//` and `/* ... */` comments and string literals before scanning and require a non-identifier preceding byte (`!is_letter(prev)`) so `// no extern` or `is_extern` never triggers false positives.
   - Update `rattle/snek_standing/src/foreign.rt` / `words.rt` to check the preceding byte (`i == 0 || !is_letter(text[i - 1])`) while keeping its simple byte scan (proven conservative over-approximation for library standing).

2. **Extend proven `Covers` checks to `Claim::Answered` and `Claim::Tested` ([`rattle/snek_plan/src/covers.rt`](/rattle/snek_plan/src/covers.rt), [`rattle/snek_standing/src/standing.rt`](/rattle/snek_standing/src/standing.rt), [`rattle/snek_ledger/src/settle.rt`](/rattle/snek_ledger/src/settle.rt)):**
   - Require `Claim::Answered` to witness a `Covers`-verified `Claim::Proven` (or `Assumes`-verified `Claim::Conditional`) verdict whose `--mir` output digest equals the input of the `Print` step producing the package, returning `Standing::Wrong` if the planner wires `Print` to unproved MIR.
   - Require `Claim::Tested` to witness `Covers` on the library chain plus the test harness step so an unrelated or unproved binary cannot settle `Standing::Tested`.
   - Update `snek/src/ledger.rs` and `snek/src/runner.rs` to match, and add a tampered-planner test in [`snek/src/runner/test.rs`](/snek/src/runner/test.rs) confirming `snek_runner` rejects `Claim::Answered` wired to unproved MIR.

3. **Verify unpacked `stdlib` files, harden `toolchain::source()`, and guard `job::copy_out` ([`snek/src/toolchain.rs`](/snek/src/toolchain.rs), [`snek/src/store/verify.rs`](/snek/src/store/verify.rs), [`rattle/snek_runner/src/seal.rt`](/rattle/snek_runner/src/seal.rt), [`rattle/snek_runner/src/job.rt`](/rattle/snek_runner/src/job.rt)):**
   - Write a deterministic `stdlib.manifest.sha256` covering `rattle`, `checked_logic`, `crates/*.{theorem,contracts,rtb}`, and `logic/**` when building/unpacking the stdlib bundle (verified against the archive's SHA-256 at unpack time).
   - Verify `stdlib.manifest.sha256` in `snek_runner` (not just the directory suffix `/stdlib-<hash>` and `rattle` binary) and in `snek cache verify`.
   - Harden `toolchain::source()` (`snek/src/toolchain.rs:140-157`) to clone with `-c core.hooksPath=/dev/null`, install `.git/info/attributes` (`* -text`), and assert `git rev-parse HEAD == pins.commit` before removing `.git`.
   - Reject symlinks (`symlink_metadata().is_file()`) in [`rattle/snek_runner/src/job.rt`](/rattle/snek_runner/src/job.rt) `copy_out` (matching [`snek/src/sandbox.rs`](/snek/src/sandbox.rs)).

4. **Isolate the Rust bootstrap runner and fail closed on ARM64 `[foreign]` checks ([`snek/src/runner/setup.rs`](/snek/src/runner/setup.rs), [`snek/src/runner/status.rs`](/snek/src/runner/status.rs), [`snek/src/main.rs`](/snek/src/main.rs), [`snek/src/plan.rs`](/snek/src/plan.rs)):**
   - Remove silent `SNEK_RUNNER=rust` / arbitrary-path ELF dispatch in `snek/src/runner/setup.rs`. Replace it with an explicit `--unsafe-rust-runner` CLI flag that: (a) routes steps to a separate `~/.cache/snek/unsafe-rust-runner/` cache root so it can never poison the proven step cache, (b) refuses `--write` and `--upload`, and (c) marks both text and JSON output as `unverified (rust runner)`. Remove arbitrary ELF path overrides (keep only verifying the pinned/bundled `snek_runner` hash, plus an explicit `--runner-for-self-test` only in `#[cfg(test)]` / `rattle/test_runner.sh`).
   - On non-x86-64 hosts (`!is_native()`), stop silently marking `[foreign]` programs `Standing::Conditional` under `Mode::HostedLinked` during `snek prove --check` when foreign C linking and `*.verdict.axioms` verification were skipped: fail closed (or report `unsupported on host` with non-zero exit unless `--skip-foreign` is explicitly passed).
   - Emit unproved `snek prove --executable snek_runner` outputs as `.tmp/proofs/snek_runner-unproved` so an unproved runner binary is never indistinguishable from a proved one.
   - Remove the unsealed Rust-only `runner/status.rs` cache bypass (or bind `status` replay strictly to verified `snek_runner` verdicts).

5. **Verification (proven vs tested):**
   - **Proven:** Re-prove `rattle/snek_plan`, `rattle/snek_standing`, `rattle/snek_ledger`, and `rattle/snek_runner` with pinned Rattle (`just mir snek_runner` / `just prove`), preserving `nothing_is_stale`, `nothing_else_is_read`, and the new `Covers` postconditions for `Answered`/`Tested`.
   - **Tested only:** Add regression tests in [`snek/src/runner/test.rs`](/snek/src/runner/test.rs), [`snek/src/modules/test.rs`](/snek/src/modules/test.rs), and [`rattle/test_runner.sh`](/rattle/test_runner.sh) covering: (a) comment/identifier containing `extern` vs real undeclared `extern "C"` failing closed, (b) tampered `Claim::Answered` wired to unproved MIR rejected by `snek_runner`, (c) tampered `stdlib/checked_logic` or `*.theorem` rejected by `snek_runner` and `snek cache verify`, (d) `--unsafe-rust-runner` refusing `--write`/`--upload` and isolating cache, and (e) ARM64 `[foreign]` `prove --check` failing closed without `--skip-foreign`. Run `just ci`.

## Related

- [Spike declarative crate-graph handoff making snek_runner the single proof planner](/quest/m12/spike-snek-runner-single-planner.md) - complementary `m12` work simplifying Rust↔`snek_runner` planning
- [Eliminate snek cache lock storms, checked-cache thrashing, and 18k-file rescans](/quest/m9/snek-cache-concurrency-and-pruning.md) - owns per-marker `checked/` verification

## Hosts

- linux - proves `snek_plan`, `snek_standing`, `snek_ledger`, and `snek_runner`, and runs `rattle/test_runner.sh`
- x86_64
- aarch64
