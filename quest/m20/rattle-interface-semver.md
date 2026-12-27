# [S] Fast Rattle Interface semver diff

## Goal

Add a fast, deterministic Rattle input-side semver checker (`rattle_ir::semver`) that compares two `.rpkg.zst` `Interface` snapshots (plus each crate's `[rs]`/`[ffi]` exports from `snek.toml`) in milliseconds without invoking `rustc`, classifying every public change as `none`, `additive`, or `breaking` with structured findings.

Non-goals: changing `mirtext`'s `SCHEMA_VERSION` or diffing AnTT `requires`/`ensures` contract expression bodies, checking Rust output (`cargo-semver-checks`), or modifying git state.

## Plan

- **Module split:** implement the pure `Interface` + export-list diff in `rattle-ir/src/semver.rs` (`rattle_ir::semver`, zero `snek` or git dependency), and add the git/MIR baseline loader helper in `snek`.
- **What is compared:** two [`rattle_ir::interface::Interface`](/rattle-ir/src/interface.rs) values (plus each crate's `targets` map and optional `[rs]`/`[ffi]` export lists from `snek.toml`):
  - **Functions & methods (`functions`):** removing a public function/method, changing `owner`, `receiver`, parameter count/types, return type, `generics`, `lifetimes`, adding `is_unsafe`, losing `is_total` (`true -> false`), adding a `requires`/`where`/`total_if` clause keyword, or removing an `ensures` clause keyword is `breaking`. Adding a new public function/method, gaining `is_total` (`false -> true`), dropping `is_unsafe` (`true -> false`), removing `requires`/`where`, or adding `ensures` is `additive`. Doc-only or parameter-name-only edits are `none`.
  - **Types (`types`):** removing a public type, changing struct vs enum kind, removing a public field, making a public field private, changing any public field's type, changing field order on `repr(C)` structs, removing an enum variant, changing a variant's `form` (`unit`/`tuple`/`named`), discriminant, or fields, changing `generics`/`lifetimes`/`reprs`, losing a trait in `implements` (`Clone`, `Debug`, `PartialEq`, `Eq`, `Hash`), losing `Copy`/`Drop` (becoming linear), losing `is_send` or `is_sync`, turning `has_owns` from `false -> true`, or adding a ghost invariant/exposed-field constraint that restricts direct construction is `breaking`. Adding a new public type, implementing a new standard trait, gaining `Send`/`Sync`, turning `has_owns` from `true -> false`, or relaxing `exposed`/`ghosts` on an already-opaque type is `additive`. Adding a field to a struct whose fields are all public or adding an enum variant (Rattle has no `#[non_exhaustive]`) is `breaking`; adding a private field to a struct that already has private fields is `none`.
  - **Conversions (`impls`):** removing or tightening a `From`/`TryFrom` impl is `breaking`; adding one is `additive`.
  - **Exports (`snek.toml` `[rs]` / `[ffi]`):** removing an entry from `exports` (or adding an export to `[ffi].refused`) is `breaking`; adding a new export is `additive`.
  - **Targets (`targets`):** dropping a target from `#![targets(...)]` is `breaking`; adding one is `additive`.
- **Structured output:** return `Report { level: Level, breaks: Vec<Finding>, additions: Vec<Finding> }` with human- and JSON-readable item paths and reasons, matching the finding shape used by [`snek-release`](/quest/m20/snek-release-plan-and-bump.md) so it plugs directly into `snek release plan` and `snek ffi publish`.
- **Baseline helper:** add a helper in `snek` that reads `mir/rpkg.sha256` from a baseline git ref/tag (or unpacked `.crate` archive) and loads the baseline `.rpkg.zst` from `~/.cache/snek/mir` (fetching from `mir_url` if absent). If the baseline has no `mir/rpkg.sha256` (e.g., first migration of an existing Rust crate to Rattle), return `Baseline::None` cleanly so callers skip the Rattle diff and still run Rust/FFI output checks.
- **Verification:** unit tests covering every breaking, additive, and `none` rule above (including doc-only edits, private-only edits, `is_total`/`is_send`/`is_sync`/`has_owns` regressions, `requires`/`ensures` keyword shifts, `repr(C)` reordering, and `Baseline::None`), plus a smoke test diffing committed `.rpkg.zst` packages in this repository against themselves (`none`, completing in milliseconds). Rattle's proof covers only the MIR; this diff is **tested**.

## Related

- [Port lean `rust2-release` `plan` and `bump` core into `snek`](/quest/m20/snek-release-plan-and-bump.md) - runs in parallel; shares the finding/level model
- [Wire Rattle input/output checks and `snek release publish`](/quest/m20/snek-release-rattle-and-publish.md) - runs this check fail-first before invoking `cargo-semver-checks`
- [Add `snek ffi publish` over platform CLIs](/quest/m20/snek-ffi-publish.md) - runs this check alongside `snek-ffi`'s `api.json` lock
