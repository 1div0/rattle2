# [M] Wire Rattle input/output checks and snek release publish

## Goal

Connect Rattle crates into `snek release plan`, `snek release bump`, and a new `snek release publish` command so publishing any Rust or Rattle-backed crate checks both the Rattle input `Interface` (milliseconds, fail-fast) and the materialized Rust output (`cargo-semver-checks`, cached and parallel) against the current semver phase, verifies materialized packages offline without `snek`, and publishes via platform `cargo publish` with crates.io OIDC Trusted Publishing, git tags, and GitHub Releases.

Non-goals: publishing FFI bindings ([`snek-ffi-publish`](/quest/m20/snek-ffi-publish.md)), building a custom crates.io HTTP uploader instead of platform `cargo publish` (except where `--archive` is explicitly passed for a prebuilt `.crate`), or adding GitHub Release PR automation (`run`/`verify`).

## Plan

- **Discover Rattle-backed Cargo packages automatically:** recognize both standalone crates (`Cargo.toml` beside `snek.toml` with `[rs]`, as in [`snek/tests/consumer`](/snek/tests/consumer)) and nested Rattle sub-crates inside an enclosing Cargo package (replacing `moq-dev/kodecs`'s `just/rattle.py` staging glue).
- **Fail-fast two-sided semver check in `snek release plan`:**
  1. **Rattle input side first (milliseconds, zero `rustc`):** verify each changed Rattle crate's committed `mir/rpkg.sha256` / `sources.sha256` freshness, load its baseline `.rpkg.zst` from the last released tag's `mir/rpkg.sha256` via `mir_url` / `~/.cache/snek/mir`, and run [`rattle-interface-semver`](/quest/m20/rattle-interface-semver.md). Record findings under `Source::RattleInterface`. If any crate already violates its `[release].policy` / `--max` ceiling, fail immediately before running `cargo doc` or `cargo-semver-checks` (unless `--all-checks` is passed to collect every finding). When the baseline tag had no `mir/rpkg.sha256` (first migration from Rust to Rattle), skip the Rattle diff with an explicit note and proceed to the Rust output check.
  2. **Rust output side second (cached & parallel):** materialize `src/generated/` for changed Rattle crates into a scratch worktree (hitting `~/.cache/snek/rs`, never dirtying the caller's checkout during `plan`), then run `snek-release`'s shared-rustdoc + parallel `cargo-semver-checks` + surface/feature/public-dependency checks against the published `.crate` on crates.io.
  3. **Speed:** skip `cargo-semver-checks` for crates whose shipped files, MIR digest, manifest, and exposed deps did not change; allow `plan --changed <rev>` to gate PRs quickly.
- **Integrate Rattle materialization into `snek release bump`:** ensure `bump`'s staged `cargo package` verification materializes Rattle crates into its scratch staging tree and runs [`snek rs verify-package`](/snek/src/rs/package.rs) checks (required `.rt`/`specs/`/`proofs/`/`mir/rpkg.sha256`, no extra `mir/` test files, `<= 10 MiB`, offline `cargo check` + `cargo test` with `snek` stripped from `PATH`) without leaving dirty `src/generated/` files behind in the working tree.
- **Implement `snek release publish`:**
  - Port the publish core from [`kixel-ai/rust2`'s `release/src/publish.rs`](https://github.com/kixel-ai/rust2/blob/6bfe7876d5de3c84f6455bcf120d5c0799dafa82/release/src/publish.rs): dependency-ordered batching (handling versioned dev-dependency cycles), crates.io Trusted Publishing OIDC token exchange (with `CARGO_REGISTRY_TOKEN` fallback + trusted-publisher registration on a crate's first release), platform `cargo publish --locked` (plus `--allow-dirty` for freshly materialized `src/generated/` in an isolated clean worktree, or `--archive FILE NAME@VERSION` for prebuilt archives), sparse-index visibility polling, `<crate>-v<version>` git tag push only after index visibility, GitHub Release creation, `--dry-run`, and idempotent resume after partial failure.
  - Refuse to publish if a Rattle crate's MIR is stale or if the commit violates `[release].policy` (unless `--no-check` is explicitly passed after an audited override).
  - Clean up any temporary worktree/materialized files on exit so the repository stays clean.
- **Tests:** end-to-end integration tests against a local sparse-index fixture and a Rattle-backed consumer crate (`snek/tests/consumer` layout) verifying:
  - A Rattle-only breaking change (e.g., removing a public Rattle function or losing `#[total]`) fails in `additive` phase before `cargo-semver-checks` runs.
  - A Rust-wrapper breaking change (with unchanged Rattle MIR) is caught by `cargo-semver-checks` in `additive` phase.
  - A compatible change materializes, passes both semver sides and offline `verify-package` without `snek` on `PATH`, bumps cleanly, and passes `snek release publish --dry-run`.
  - First migration of a Rust crate to Rattle skips the Rattle baseline diff and still enforces Rust output compatibility against the published Rust `.crate`.
- **Docs:** document `snek release {plan, bump, publish}` and the `[release]` `snek.toml` table in [`docs/proving.md`](/docs/proving.md), explicitly noting that Rattle proves the MIR while semver checking, materialization, and publishing are **tested**.

## Required

- [Fast Rattle `Interface` semver diff](/quest/m20/rattle-interface-semver.md) - supplies the fast Rattle input-side check
- [Port lean `rust2-release` `plan` and `bump` core into `snek`](/quest/m20/snek-release-plan-and-bump.md) - supplies `snek-release`, `[release]` config, and cached `cargo-semver-checks`

## Related

- [Remove rust2, and say what it still holds](/quest/m14/delete-rust2.md) - once this lands, `rust2/release`'s core has its home in `snek`
- [Add `snek ffi publish` over platform CLIs](/quest/m20/snek-ffi-publish.md) - sibling publish command for non-Rust FFI packages
