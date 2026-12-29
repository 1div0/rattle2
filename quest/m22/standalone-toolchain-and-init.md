# [S] Standalone snek toolchain and snek init project scaffolding

## Goal

Let someone who just installed `snek` verify their host, fetch the pinned Rattle toolchain outside any checkout, and scaffold a minimal working Rattle project in one command (`snek init`) that proves and emits Rust immediately without cloning `kixel-ai/snek` or hand-writing manifests.

Non-goals: auto-fetching LLVM 23 / Binaryen 133 (handled in [`auto-managed-llvm-and-binaryen-bundles.md`](/quest/m22/auto-managed-llvm-and-binaryen-bundles.md)), switching root `snek.toml`'s `mir_url` away from `mir.moq.dev` before `snek.kixel.me/mir` is live (handled in [`publish-tools-bundles-and-mir-cutover.md`](/quest/m22/publish-tools-bundles-and-mir-cutover.md)), or changing any Rattle proof rules.

## Plan

- **Standalone `snek toolchain`:**
  - Update [`snek/src/cmd/host.rs`](/snek/src/cmd/host.rs) (`toolchain()`) so when invoked outside a repository containing a root `snek.toml`, it falls back to the embedded `snek.toml` bundled by [`snek/build.rs`](/snek/build.rs) instead of failing in `Repo::find()`. When invoked inside a repository with a root `snek.toml`, keep honoring that repo's `snek.toml` (including overrides for `[rattle]` and `mir_url`).
  - Add clear up-front prerequisite checks and actionable diagnostics in `snek toolchain`:
    - Verify `curl` and `git` are on `PATH` before downloading/cloning, naming what is missing.
    - On `x86_64-linux` (when `SNEK_RUNNER` is not set to `rust` or an explicit path), verify a C compiler (`cc`) is on `PATH` before bootstrapping `rattle/snek_runner`, naming `cc` (e.g. install `gcc`/`clang` or `build-essential`) rather than letting `image.sh` fail late with a raw subshell error.
- **`snek init` subcommand:**
  - Add `Task::Init` in [`snek/src/main.rs`](/snek/src/main.rs) (`snek init [DIR] [--name CRATE] [--mir-url URL]`), refusing to overwrite existing non-empty project files (`snek.toml`, `rattle/<name>/`) unless empty.
  - Validate `--name` (defaulting to the sanitized directory name, or `hello` if none is valid) as a legal Rattle crate identifier (`[a-z][a-z0-9_]*`, refusing reserved names like `core`, `std`, `alloc`, `arena`, `record`).
  - Write:
    - Root `snek.toml` with `mir_url` copied from the bundled default `snek.toml` (so cutting over to `https://snek.kixel.me/mir` later updates `snek init` automatically with zero hardcoded URL duplication) and `crates_dir = "rattle"`.
    - `.gitignore` ignoring `.tmp/` (appending `.tmp/` only if absent when `.gitignore` already exists).
    - `.gitattributes` with `rattle/** -text` (preventing Windows CRLF hash mismatches).
    - `rattle/<name>/snek.toml` (`deps = ["record"]`, `[rs]` with one `#[total]` export and recorded `calls` script), `rattle/<name>/src/main.rt` (minimal `#[total]` function with a real `ensures` contract plus `recorded()` / `main()`), and `rattle/<name>/proofs/Lib.antt` importing `default_tactic`.
  - Print a short plain-English next-steps block (`snek toolchain`, `snek check <name>`, `snek prove --write <name>`, `snek rs emit <name>`, `snek ffi <name> --lang python`).
- **Verification (tested only; Rattle proves the generated starter crate's 64-bit MIR):**
  - Add unit tests in `snek` for `snek init` validation, idempotent refusal on existing files, and bundled-pin fallback for `snek toolchain`.
  - Extend [`snek/tests/standalone.sh`](/snek/tests/standalone.sh) to run `snek toolchain` in an empty non-repo directory, then `snek init demo`, `snek check demo`, `snek prove --write demo`, and `snek rs emit demo` on proving hosts (`x86_64-linux`, `aarch64-linux`, `aarch64-darwin`), and verify `snek init` + `snek status` works cleanly on non-proving hosts too.

## Related

- [Auto-managed LLVM 23 and Binaryen 133 bundles](/quest/m22/auto-managed-llvm-and-binaryen-bundles.md) - adds `snek toolchain --llvm` on top of standalone `snek toolchain`
- [Publish LLVM/Binaryen tool bundles and cut over `mir_url` to `snek.kixel.me/mir`](/quest/m22/publish-tools-bundles-and-mir-cutover.md) - flips the bundled default `mir_url` inherited by `snek init` and standalone `snek toolchain`
