# [S] Add snek fmt wrapping Rattle's tools/format and antt fmt

## Goal

Add `snek fmt [--check] [PATH...]` to format `.rt` files using the bundled `stdlib/rattle_format` binary and `.antt` files using the bundled `stdlib/antt fmt` binary (added to all three platform `stdlib` tarballs by [`/quest/m19/wire-antt-solver-in-stdlib.md`](/quest/m19/wire-antt-solver-in-stdlib.md)), keeping formatting opt-in / changed-files-only (and skipping generated `snek ffi` glue files) so frozen shadow ports and generated crates are never churned.

Non-goals: rebuilding `stdlib` tarballs separately for formatting (folded into [`/quest/m19/wire-antt-solver-in-stdlib.md`](/quest/m19/wire-antt-solver-in-stdlib.md)), bulk-reformatting the ~300 frozen shadow `.rt`/`.antt` crates in `rattle/`, adding `snek fmt` as a blocking gate across untouched legacy crates, re-proving `tools/format` inside `snek`, or rewriting `tools/format`'s layout rules.

## Plan

Decided 2026-12-29 (maintainer, `/quest-plan` 24h PR audit):
- ✅ Fold bundling static `rattle_format` and `antt` binaries into [`/quest/m19/wire-antt-solver-in-stdlib.md`](/quest/m19/wire-antt-solver-in-stdlib.md) (the next real `[rattle].commit` pin bump that already rebuilds all three platform `stdlib` tarballs) and make this quest require that one, avoiding standalone 3-platform tarball churn for an opt-in formatter in an LLM-first repo (rejected: rebuilding all 3 `stdlib` tarballs solely for `snek fmt` now).

Decided 2026-12-28 (maintainer, `/quest-plan`, refined in PR `#660` round-1 review):
- ✅ Expose opt-in / changed-files-only `snek fmt [--check] [PATH...]` backed by the bundled `stdlib/rattle_format` and `stdlib/antt` binaries (rejected: building `rattle_format` on demand on every repo and skipping `antt fmt`; bulk-reformatting frozen shadow crates).

1. **Implement `snek fmt [--check] [PATH...]` in [`snek/src/`](/snek/src):**
   - Accept files, crate names, or directories (defaulting to changed `.rt`/`.antt` files in git when no path is given, so callers and downstream repos like `moq`, `kodecs`, and `klaw` can run `snek fmt --check` on touched files).
   - **Skip generated and Rust-shared files in both `snek fmt` and `snek fmt --check`:**
     - Skip files starting with the `snek ffi` generated header (`Written by \`snek ffi\`. Do not edit.`, e.g. `rattle/slab_c/src/functions.rt`) and crates marked `[generated]` in `snek.toml`, so formatting never breaks `snek ffi` equality tests or dirties committed MIR hashes.
     - Skip the three Rust-shared `.rt` files kept under `rustfmt` in [`nix/fmt.nix`](/nix/fmt.nix), and let `rattle_format` honor `#[rattlefmt::skip]`.
   - Dispatch `.rt` files to `stdlib/rattle_format`: for `--check`, format into a temporary copy and diff against the source (exiting non-zero with a concise unified diff on mismatch), surfacing `rattle_format`'s explicit refusals (`WouldChangeProgram`, BOMs, Unix shebangs) loudly.
   - Dispatch `.antt` files to `stdlib/antt fmt [--check]`: verify upfront how `antt fmt` resolves operator fixities on crate `specs/*.antt` and `proofs/*.antt` files (mounting `stdlib/logic` or checking standalone fixity lookup); fail loudly rather than silently misformatting if fixity resolution fails on a file.

2. **Tests & docs:**
   - Add integration tests in `snek` covering `.rt` formatting, `.rt` `--check` pass/fail, `.rt` `WouldChangeProgram`/syntax refusal, `.antt` formatting and `--check`, idempotency (formatting twice is a no-op), skipping generated `snek ffi` files in both modes, and running on permanent crates (`rattle/snek_key`, `rattle/sha256`, `rattle/mir2llvm_wide`).
   - Document `snek fmt` in [`docs/proving.md`](/docs/proving.md) and [`docs/development.md`](/docs/development.md), keeping [`just/format.sh`](/just/format.sh) free of legacy shadow-port churn (optionally adding a `just fmt-rattle` helper recipe).
   - **Proven vs tested:** the bundled `rattle_format` binary is compiled `--unproved` and is **unproved and tested only** in `snek`. `snek fmt` CLI orchestration, `--check` diffing, `antt fmt`, and skip rules are **tested only**.

## Required

- [Wire antt/lib/solver and formatter binaries into snek stdlib bundle after kixel-ai/rattle#89](/quest/m19/wire-antt-solver-in-stdlib.md) - bundles static `stdlib/rattle_format` and `stdlib/antt` during the next real pin-bump `stdlib` rebuild

## Hosts

- linux - runs `snek fmt` integration tests and `just ci`
