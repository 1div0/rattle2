# [M] Add snek ffi publish over platform CLIs

## Goal

Add `snek ffi publish CRATE` (sibling to [`snek ffi pack`](/quest/m13/ffi-release.md)) to gate FFI releases against `[release].policy` in root `snek.toml` using both the Rattle input `Interface` diff and `snek-ffi`'s `api.json` lock, verify packed artifacts match the current commit and MIR, and publish packages for the eight native languages plus web (`snek js`) by invoking each ecosystem's native platform CLI, with `--dry-run` and idempotent resume.

Non-goals: writing custom registry HTTP uploaders instead of invoking platform tools, building the packages themselves (owned by [`m13/ffi-release`](/quest/m13/ffi-release.md)), or publishing Rust crates (owned by [`snek-release-rattle-and-publish`](/quest/m20/snek-release-rattle-and-publish.md)).

## Plan

- **CLI shape:** `snek ffi publish <CRATE_OR_LIBRARY> --version <VER> --lang <c,cpp,go,swift,python,kotlin,node,react-native,web> [--artifacts <DIR>] [--baseline <REV>] [--max <fix|additive|breaking>] [--dry-run] [--no-check]` (reading default phase from root `snek.toml` `[release].policy`; default baseline is the latest `<name>-v*` git tag, or skipped cleanly on first release).
- **Fail-fast semver gate (milliseconds):**
  1. Verify committed MIR freshness for every crate in the target (single crate or `library.toml` multi-crate library).
  2. Run [`rattle-interface-semver`](/quest/m20/rattle-interface-semver.md) against the baseline tag's `mir/rpkg.sha256` -> `.rpkg.zst` across all languages (including Python, Node, React Native, and Web; skipped cleanly on first release).
  3. Compare the current FFI surface against the baseline tag's `api.json` using [`snek-ffi/src/lock.rs`](/snek-ffi/src/lock.rs) whenever an `api.json` exists or C-family targets (`c`, `cpp`, `go`, `swift`) are requested (extending `Lock` to report compatible additions alongside breaks so `fix`, `additive`, and `breaking` phases are all enforced consistently).
  4. Refuse to publish if either side exceeds the active `[release].policy` / `--max` ceiling, naming every offending item.
- **Artifact attestation check:** before invoking any uploader, verify the packed artifacts from `snek ffi pack` exist for every requested `--lang`, match the exact target version, git commit, and committed `mir/rpkg.sha256` digests embedded by `snek ffi pack`, and refuse stale or mixed-commit archives loudly.
- **Platform-CLI dispatch (no custom registry clients):**
  - **Node, React Native, Web (`snek js`):** `npm publish` (`--provenance` under OIDC; `npm publish --dry-run` for `--dry-run`), checking registry first to skip already-published versions idempotently.
  - **Python:** `uv publish` (or `twine upload`, supporting PyPI OIDC Trusted Publishing; `twine check` + dry validation for `--dry-run`).
  - **Kotlin / Java:** invoke the Gradle/Maven publish task (or Maven Central Portal CLI) on the packed JAR/AAR (`--dry-run` verifies POM/metadata locally).
  - **Swift:** upload the XCFramework archive and update/verify the SwiftPM `Package.swift` checksum via `gh release` + git tag (`--dry-run` prints planned tag/assets without pushing).
  - **Go:** tag the Go module version and upload native library archives via `gh release` matching `snek ffi pack`'s Go module layout.
  - **C / C++:** upload archives and `SHA256SUMS` via `gh release`.
  - Check required tool availability and credentials up front before uploading the first target, and resume cleanly if a partial run already published some ecosystems.
- **Tests:** offline integration tests using stubbed platform CLIs on `PATH` (recording exact commands/env) covering:
  - Phase-gate refusal on both a Rattle `Interface` break and an `api.json` C-ABI/shape break in `fix` and `additive` phases.
  - Refusal of stale or mismatched-MIR packed artifacts.
  - `--dry-run` validation and idempotent skip when a version is already published.
  - Exact CLI invocation per language target (`c`, `cpp`, `go`, `swift`, `python`, `kotlin`, `node`, `react-native`, `web`).
- **Docs:** document `snek ffi publish` in [`docs/snek-ffi.md`](/docs/snek-ffi.md), stating clearly that Rattle's proof covers the MIR and that packaging, semver diffing, and publishing are **tested**.

## Required

- [Pack the bindings for every registry, reproducibly](/quest/m13/ffi-release.md) - produces the packed FFI artifacts and embedded MIR/commit metadata that `snek ffi publish` verifies and uploads
- [Fast Rattle `Interface` semver diff](/quest/m20/rattle-interface-semver.md) - supplies the fast Rattle input-side check

## Related

- [Wire Rattle input/output checks and `snek release publish`](/quest/m20/snek-release-rattle-and-publish.md) - sibling publisher for Rust crates sharing `[release]` phase config in `snek.toml`
