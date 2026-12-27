# Semver-gated releases and publishing (`snek release` and `snek ffi publish`)

## Goal

Give `snek` a fast, semver-phase-gated release and publish workflow that replaces `release-plz` across Rattle-backed and pure-Rust workspaces (`snek release {plan, bump, publish}`) and publishes packed FFI libraries across registries (`snek ffi publish`), checking both Rattle input interfaces and generated Rust/FFI outputs via platform tools before any publish.

Non-goals: building custom registry upload protocols instead of calling platform tools (`cargo`, `cargo-semver-checks`, `npm`, `uv`/`twine`, Gradle/Maven, `gh release`), porting `rust2-release`'s GitHub PR-bot (`run`/`verify`) while `kixel-ai/quest`'s `main`/`stable` rollout is in flux, diffing AnTT `requires`/`ensures` contract bodies, or blocking `m19` (`snek-v0.2.0` / rename) and [`m13/ffi-release`](/quest/m13/ffi-release.md).

## Plan

- **Architecture:** add a standalone workspace crate `snek-release` (wired into [`snek`](/snek/Cargo.toml) behind an optional `release` feature, enabled in `default`) so release changes never invalidate Rattle proof crates. Port the lean core of [`kixel-ai/rust2`'s `release/`](https://github.com/kixel-ai/rust2/tree/6bfe7876d5de3c84f6455bcf120d5c0799dafa82/release) (`plan`, `bump`, `publish`, cached shared-rustdoc + parallel `cargo-semver-checks`, surface/feature/public-dep checks, `policy` ceilings, groups, `post-bump`, external `check` hook, OIDC Trusted Publishing, `--archive`, `--candidate`) and omit its GitHub PR-bot (`run`/`verify`/`github.rs` PR loop).
- **Single config home (`snek.toml` `[release]`):** store `policy` (`fix`, `additive`, `breaking`), `groups`, `post-bump`, and `check` exclusively under `[release]` in root `snek.toml`. Make `[rattle]` optional in `snek.toml` when a repository has no Rattle crates (so pure-Rust workspaces like `rind` or `crabx` need only a minimal `snek.toml`), and refuse `[workspace.metadata.release]` in `Cargo.toml` loudly so two files never disagree.
- **Fast fail-first pipeline:**
  1. **Milliseconds (zero `rustc`):** check MIR freshness, diff the `.rpkg.zst` `Interface` against the last released tag's `mir/rpkg.sha256` (fetched from `mir_url` / `~/.cache/snek/mir`), and for FFI libraries check `snek-ffi`'s `api.json` lock. If any crate already exceeds its `[release].policy` ceiling, fail immediately before invoking `rustc`.
  2. **Seconds (shared & cached):** materialize Rattle crates into a scratch worktree (hitting `~/.cache/snek/rs`), build one shared rustdoc per side with baseline rustdoc JSON cached in `~/.cache/snek/release/rustdoc`, and run `cargo-semver-checks` in parallel (1 per core) only on changed crates.
  3. **Publish via platform tools:** verify materialized crates offline with `snek rs verify-package` and publish with `cargo publish`; publish `snek ffi pack` outputs via each ecosystem's native CLI (`npm publish`, `uv publish`/`twine`, Gradle/Maven, `gh release` + git tags).
- **What is proven vs tested:** Rattle's proof covers only each crate's MIR. Semver classification, Rattle `Interface` diffing, generated Rust/FFI checking, materialization, and publishing are **tested**.
- **Downstream adoption:** migrating `moq-dev/moq`, `moq-dev/kodecs`, and pure-Rust workspaces off `release-plz` and `just/rattle.py` follows as separate cross-repo issues once these quests land.

**Decisions (2026-12-27, maintainer):**

- ✅ Port the lean core of `kixel-ai/rust2`'s `rust2-release` (`plan`, `bump`, `publish`, cached `cargo-semver-checks`, `policy` ceilings) into `snek` and drop its GitHub PR-bot (`run`/`verify`) for now, letting us retire `rust2/release` too (rejected: writing a minimal new wrapper from scratch; porting `run`/`verify` PR automation while `main`/`stable` is in flux).
- ✅ Model three semver phases (`fix`, `additive`, `breaking`) per workspace/crate (overridable via `--max`), following Cargo `0.x` semantics (breaking = minor, additive = patch; `>=1.0`: breaking = major, additive = minor; `0.0.x`: every bump is breaking) (rejected: version-derived-only gating without phase config; two-phase `additive`/`breaking` without `fix`).
- ✅ Diff the existing `.rpkg.zst` `Interface` against the last released tag's `.rpkg.zst` from `mir_url` for millisecond Rattle input-side checks with zero `mirtext` schema changes, deferring AnTT `requires`/`ensures` contract body diffing (rejected: bumping `mirtext` schema to embed contract expressions; output-only checking without a Rattle input diff).
- ✅ Split publishing into two independent steps over platform CLIs: Rust crate semver + publish now, and FFI package publish after [`m13/ffi-release`](/quest/m13/ffi-release.md) (rejected: deferring FFI publish planning altogether; lockstep combined Rust+FFI publishing).
- ✅ Keep all release/phase config under `[release]` in root `snek.toml` (making `[rattle]` optional for pure-Rust repos and refusing `[workspace.metadata.release]` in `Cargo.toml`) so `snek` has one config file (rejected: splitting Cargo workspace config into `Cargo.toml` and non-Cargo config into `snek.toml`).
- ✅ Use `snek release {plan, bump, publish}` for workspace/Rust+Rattle releases and `snek ffi publish` (sibling to `snek ffi pack`) for FFI packages (rejected: top-level `snek semver`/`snek bump`/`snek publish`).
