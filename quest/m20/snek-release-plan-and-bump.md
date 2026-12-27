# [M] Port lean rust2-release plan and bump core into snek

## Goal

Port the lean `plan` and `bump` engine from [`kixel-ai/rust2`'s `release/`](https://github.com/kixel-ai/rust2/tree/6bfe7876d5de3c84f6455bcf120d5c0799dafa82/release) into a new workspace crate `snek-release` wired into `snek` (`snek release plan`, `snek release bump`), enforcing three-phase semver ceilings (`fix`, `additive`, `breaking`) configured exclusively under `[release]` in root `snek.toml`.

Non-goals: porting `rust2-release`'s GitHub PR-bot (`run`, `verify`, `units`, release-PR branch management), Rattle crate auto-materialization / `.rpkg` diffing (wired in [`snek-release-rattle-and-publish`](/quest/m20/snek-release-rattle-and-publish.md)), or `publish` (also wired there).

## Plan

- **Crate & feature layout:** add `snek-release` as a workspace member in [`Cargo.toml`](/Cargo.toml) and wire it into [`snek/Cargo.toml`](/snek/Cargo.toml) behind `release = ["dep:snek-release"]` (enabled in `default`). Editing `snek-release` must not invalidate Rattle proof caches.
- **What to port from `kixel-ai/rust2` (`6bfe7876`, `release/src/`):**
  - Port: `index.rs`, `archive.rs`, `workspace.rs`, `detect.rs`, `rustdoc.rs`, `surface.rs`, `api.rs`, `external.rs`, `solve.rs`, `plan.rs`, `bump.rs`, `git.rs`, `toolchain.rs`, keeping the Cargo `0.x`/`1.x` semver rules, fixed-point solver, version groups, `post-bump` hook, external `check` JSON hook, `plan --candidate <rev>` trial merge, and staged-registry `bump` packaging check.
  - Drop: `run.rs`, `units.rs`, `verify`, and GitHub PR-bot code in `github.rs` (keeping only the minimal GitHub/HTTP helpers needed by `publish` in the follow-up quest).
  - Keep `snek`'s strict workspace lints (`deny(clippy::unwrap_used, ...)` in `snek`) and reuse existing workspace dependencies (`anyhow`, `serde`, `serde_json`, `sha2`, `tar`, `tempfile`, `toml`) rather than duplicating versions.
- **Speed & scoping:**
  - Cache baseline rustdoc JSON in `~/.cache/snek/release/rustdoc` (and `.crate` archives in `~/.cache/snek/release/crates`) keyed by `(crate, version, cksum, rustc -vV, features)`, running one shared `cargo doc` per side and `cargo-semver-checks` in parallel (1 per core) only for crates whose shipped code, manifest, or exposed deps changed.
  - Add `--package <NAME>` and `--changed <REV>` flags to `snek release plan` so local dev and PR merge-queue checks inspect only touched crates and their reverse dependencies instead of the whole workspace.
- **Single config source (`snek.toml` `[release]`):**
  - Add an optional `[release]` table to [`snek`'s root manifest](/snek/src/manifest.rs) supporting `policy` (`default` plus per-crate or per-group ceilings: `fix`, `additive`, `breaking`), `groups`, `post-bump`, and `check`.
  - Make `[rattle]` and `repository` optional in root `snek.toml` when no Rattle crates are present (failing loudly with a clear message if any Rattle command such as `prove`, `check`, `fetch`, or `toolchain` runs without them).
  - Refuse `[workspace.metadata.release]` in `Cargo.toml` loudly so a repository never splits config between `Cargo.toml` and `snek.toml`.
  - Enforce `[release].policy` by default in `snek release plan` (`--max <fix|additive|breaking>` applies/tightens a ceiling; `--no-check` prints the plan without exiting nonzero on policy violations).
- **Platform tool availability:** add `cargo-semver-checks` to [`nix/shells/default.nix`](/nix/shells/default.nix) for local dev/CI and fail loudly with an actionable install hint if `cargo-semver-checks` is missing from `PATH`.
- **Tests:** port the planner, bumper, policy-ceiling, `0.x`/`1.x` semver, group, and `--candidate` integration tests from `rust2/release/tests/` using an offline local-directory sparse index fixture, plus tests covering `[release]` in `snek.toml` without `[rattle]`, refusal of `[workspace.metadata.release]`, and `--changed <REV>` scoping. Verify on Linux and macOS. This crate is **tested**, not proven.

## Related

- [Fast Rattle `Interface` semver diff](/quest/m20/rattle-interface-semver.md) - runs in parallel; plugs into `snek-release` next
- [Wire Rattle input/output checks and `snek release publish`](/quest/m20/snek-release-rattle-and-publish.md) - completes the Rust+Rattle release pipeline on top of this crate
- [Remove rust2, and say what it still holds](/quest/m14/delete-rust2.md) - retires `kixel-ai/rust2/release` once this and `publish` land
