# [M] Add snek fmt wrapping Rattle's proved tools/format and antt fmt

## Goal

Add `snek fmt [--check] [PATH...]` to format `.rt` files using Rattle's proved `tools/format` (`rattle_format`) and `.antt` files using `antt fmt`, bundling both binaries in the `stdlib` tarball ([`rattle/stdlib.sh`](/rattle/stdlib.sh) already compiles `antt` to generate `listings.rt` and discards it; `rattle_format` compiles cleanly from the pinned checkout alongside `mirtext`/`interpret`/`lines`, via `mir2llvm` on non-x86-64 hosts) while keeping formatting opt-in / changed-files-only so frozen shadow ports are never churned.

Non-goals: bulk-reformatting the ~300 frozen shadow `.rt`/`.antt` crates in `rattle/`, adding `snek fmt` as a blocking gate across untouched legacy crates, or rewriting `tools/format`'s layout rules.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Bundle `rattle_format` and `antt` inside the `stdlib` tarball (reusing the `antt` binary `rattle/stdlib.sh` already builds for `listings.rt`, and compiling `rattle_format` alongside `mirtext`/`interpret`/`lines` via `mir2llvm` off x86-64) and expose opt-in / changed-files-only `snek fmt [--check] [PATH...]` (rejected: building `rattle_format` on demand on every repo and skipping `antt fmt`; bulk-reformatting frozen shadow crates).

1. **Bundle `rattle_format` and `antt` in `stdlib`:**
   - Keep the `antt` binary that [`rattle/stdlib.sh`](/rattle/stdlib.sh#L50-L62) already compiles (on both `x86_64-linux` and `aarch64-linux`, and matching the Darwin build once [`/quest/m19/macos-arm64-proving.md`](/quest/m19/macos-arm64-proving.md) lands) as `stdlib/antt` inside the tarball (recording its license notice if needed).
   - Build `rattle_format` (`tools/format/cli/src/main.rt`, depending only on `compiler/{base,base/walk,syntax}` + `library/std`) alongside `mirtext`/`interpret`/`lines` in [`rattle/steps.py`](/rattle/steps.py), [`rattle/hosted/compiler.py`](/rattle/hosted/compiler.py) (invoked by [`rattle/packages.sh`](/rattle/packages.sh)), and [`rattle/bootstrap-arm64-tools.sh`](/rattle/bootstrap-arm64-tools.sh), bundling it as `stdlib/rattle_format`.
   - Rebuild and upload the `x86_64-linux` and `aarch64-linux` `stdlib` tarballs and update [`snek.toml`](/snek.toml) + affected `sources.sha256` hashes. Note: `rattle_format` handles `#![...]` inner attributes and only refuses BOMs, Unix shebang `#!` lines, or files where the proved token/AST equivalence check returns `WouldChangeProgram`.

2. **Implement `snek fmt [--check] [PATH...]` in [`snek/src/`](/snek/src):**
   - Accept files, crate names, or directories (defaulting to changed `.rt`/`.antt` files in git when no path is given, or explicit paths so callers and downstream repos like `moq`, `kodecs`, and `klaw` can run `snek fmt --check` on touched files).
   - Dispatch `.rt` files to `stdlib/rattle_format`: for `--check`, format into a temporary copy and diff against the source (exiting non-zero with a concise unified diff on mismatch), surfacing `rattle_format`'s explicit refusals loudly. Skip or respect `#[rattlefmt::skip]` (built into `rattle_format`) and the three Rust-shared files kept under `rustfmt` in [`nix/fmt.nix`](/nix/fmt.nix).
   - Dispatch `.antt` files to `stdlib/antt fmt [--check]`: verify upfront how `antt fmt` resolves operator fixities on crate `specs/*.antt` and `proofs/*.antt` files (passing mounted `stdlib/logic` paths or verifying standalone fixity lookup); fail loudly rather than silently misformatting if fixity resolution fails on a file.

3. **Tests & docs:**
   - Add integration tests in `snek` covering `.rt` formatting, `.rt` `--check` failure/pass, `.rt` `WouldChangeProgram`/syntax refusal, `.antt` formatting and `--check`, idempotency (formatting twice is a no-op), and running on permanent crates (`rattle/snek_key`, `rattle/sha256`, `rattle/mir2llvm_wide`).
   - Document `snek fmt` in [`docs/proving.md`](/docs/proving.md) and [`docs/development.md`](/docs/development.md), keeping [`just/format.sh`](/just/format.sh) free of legacy shadow-port churn (optionally adding a `just fmt-rattle` helper recipe).
   - **Proven vs tested:** `rattle_format`'s token, comment, and AST preservation is **proven** by Rattle on its 64-bit MIR (`tools/format/specs/Formatting.antt`; `#[derive]`-attributed and `#[rattlefmt::skip]` items are tested only per its README). `snek fmt` CLI orchestration, `--check` diffing, `mir2llvm`-compiled `rattle_format` on non-x86-64 hosts, `antt fmt`, and bundle packaging are **tested only**.

## Related

- [Enable native aarch64-darwin proving on macOS via mir2llvm](/quest/m19/macos-arm64-proving.md) - Darwin `stdlib` bundle should include `antt` and `rattle_format` consistently once macOS proving lands

## Hosts

- linux
- x86_64 - builds/uploads x86-64 `stdlib` bundle with `rattle_format` and `antt`
- aarch64 - builds/uploads ARM64 `stdlib` bundle via `mir2llvm` and runs `just ci`
