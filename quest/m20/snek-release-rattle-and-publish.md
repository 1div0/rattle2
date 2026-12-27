# [M] Wire Rattle input/output checks and snek release publish

## Goal

Connect Rattle crates into `snek release plan`, `snek release bump`, and a new `snek release publish` command so publishing any Rust or Rattle-backed crate checks both the Rattle input `Interface` (milliseconds, fail-fast, scoped to published exports) and the materialized Rust output (`cargo-semver-checks`, cached and parallel) against the current semver phase, verifies materialized packages offline without `snek` (including multi-crate bumps against the staged registry), and publishes via platform `cargo publish` with crates.io OIDC Trusted Publishing, git tags, and GitHub Releases.

Non-goals: publishing FFI bindings ([`snek-ffi-publish`](/quest/m20/snek-ffi-publish.md)), building a custom crates.io HTTP uploader instead of platform `cargo publish` (except where `--archive` is explicitly passed for a prebuilt `.crate`), or adding GitHub Release PR automation (`run`/`verify`).

## Plan

- **Discover and materialize standalone & nested Rattle-backed Cargo packages:** recognize both standalone crates (`Cargo.toml` beside `snek.toml` with `[rs]`, as in [`snek/tests/consumer`](/snek/tests/consumer)) and nested Rattle sub-crates inside an enclosing Cargo package (replacing `moq-dev/kodecs`'s `just/rattle.py` staging glue). Extend [`snek/src/rs/package.rs`](/snek/src/rs/package.rs) (`materialize`, `verify`, `check`, and `check_contents`) so nested Rattle sub-crates materialize into their sub-crate's `src/generated/` and validate against their enclosing package's `Cargo.toml` and relative paths.
- **Fail-fast two-sided semver check in `snek release plan`:**
  1. **Rattle input side first (milliseconds, zero `rustc`):** verify each changed Rattle crate's committed `mir/rpkg.sha256` / `sources.sha256` freshness, load its baseline `.rpkg.zst` from the last released tag's `mir/rpkg.sha256` via `mir_url` / `~/.cache/snek/mir`, and run [`snek-semver`](/quest/m20/rattle-interface-semver.md) filtered to items reachable from the package's `[rs].exports` (reporting breaks in unexported internal `pub` items as non-gating notes so internal sibling-crate refactors never false-fail a `fix`/`additive` release). Record gating findings under `Source::RattleInterface`. If any crate already violates its `[release].policy` / `--max` ceiling (same tighten-only `--max` rule as `snek release plan`), fail immediately before running `cargo doc` or `cargo-semver-checks` (unless `--all-checks` is passed to collect every finding). Handle `Baseline::Missing` (first migration from Rust to Rattle) and `Baseline::OlderSchema` cleanly with explicit notes and proceed to the Rust output check.
  2. **Rust output side second (cached & parallel):** materialize `src/generated/` for changed Rattle crates into a scratch worktree (hitting `~/.cache/snek/rs`, never dirtying the caller's checkout during `plan`), then run `snek-release`'s shared-rustdoc + parallel `cargo-semver-checks` + surface/feature/public-dependency checks against the published `.crate` on crates.io.
  3. **Speed:** skip `cargo-semver-checks` for crates whose shipped files, MIR digest, manifest, and exposed deps did not change; allow `plan --changed <rev>` to gate PRs quickly.
- **Integrate Rattle materialization & staged-registry verification into `snek release bump`:** extend [`package::verify`](/snek/src/rs/package.rs) to accept an optional Cargo config / staged directory source so `bump` runs all offline `cargo fetch` / `check` / `test` calls against `bump`'s staged registry (allowing two or more dependent workspace crates bumped together to resolve each other's unpublished versions!). Verify every Rattle-backed crate's contents (`.rt`, `specs/`, `proofs/`, `mir/rpkg.sha256`, no extra `mir/` test files, `<= 10 MiB`, no `snek` on `PATH`) inside the scratch staging tree without leaving dirty `src/generated/` files behind in the working tree.
- **Implement `snek release publish`:**
  - Port the publish core from [`kixel-ai/rust2`'s `release/src/publish.rs`](https://github.com/kixel-ai/rust2/blob/6bfe7876d5de3c84f6455bcf120d5c0799dafa82/release/src/publish.rs): dependency-ordered batching (handling versioned dev-dependency cycles), crates.io Trusted Publishing OIDC token exchange (with `CARGO_REGISTRY_TOKEN` fallback + trusted-publisher registration on a crate's first release), platform `cargo publish --locked` (plus `--allow-dirty` for freshly materialized `src/generated/` in an isolated clean worktree, or `--archive FILE NAME@VERSION` for prebuilt archives), sparse-index visibility polling, `<crate>-v<version>` git tag push only after index visibility, GitHub Release creation, `--dry-run`, and idempotent resume after partial failure.
  - Refuse to publish if a Rattle crate's MIR is stale or if the commit violates `[release].policy` / `--max` (tighten-only; `--no-check` ignores `[release].policy` only when explicitly passed).
  - Clean up any temporary worktree/materialized files on exit so the repository stays clean.
- **Tests:** end-to-end integration tests against a local sparse-index fixture covering:
  - A standalone Rattle-backed consumer crate (`snek/tests/consumer` layout) AND a nested Rattle sub-crate inside an enclosing Cargo package (`kodecs`-style layout).
  - A two-crate dependent workspace (`core` + `codec`) bumped and verified together against the staged registry.
  - A Rattle-only breaking change on an exported item fails in `additive` phase before `cargo-semver-checks` runs, while a breaking change on an unexported internal `pub` helper is reported only as a note and passes.
  - A Rust-wrapper breaking change (with unchanged Rattle MIR) is caught by `cargo-semver-checks` in `additive` phase.
  - First migration of a Rust crate to Rattle (`Baseline::Missing`) skips the Rattle baseline diff and still enforces Rust output compatibility against the published Rust `.crate`.
  - Compatible changes materialize, pass both semver sides and offline `verify-package` without `snek` on `PATH`, bump cleanly, and pass `snek release publish --dry-run`.
- **Docs:** document `snek release {plan, bump, publish}` and the `[release]` `snek.toml` table in [`docs/proving.md`](/docs/proving.md), explicitly noting that Rattle proves the MIR while semver checking, materialization, and publishing are **tested**.

## Required

- [Fast Rattle Interface semver diff](/quest/m20/rattle-interface-semver.md) - supplies `snek-semver` for the fast Rattle input-side check
- [Port lean rust2-release plan and bump core into snek](/quest/m20/snek-release-plan-and-bump.md) - supplies `snek-release`, `[release]` config, and cached `cargo-semver-checks`

## Related

- [Remove rust2, and say what it still holds](/quest/m14/delete-rust2.md) - once this lands, `rust2/release`'s core has its home in `snek`
- [Add snek ffi publish over platform CLIs](/quest/m20/snek-ffi-publish.md) - sibling publish command for non-Rust FFI packages
