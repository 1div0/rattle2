# [S] Merge per-crate FFI parts and may-panic for multi-crate libraries

## Goal

Merge each listed crate's `[ffi] parts` and `may-panic` from its own `snek.toml` when `snek-ffi` reads a `library.toml` — failing loudly on conflicting declarations while tolerating unused `parts` from subsetted crate exports — so C, C++, Go, Swift, Python, and Node/React Native multi-crate libraries handle borrowed private-field types consistently with single-crate bindings.

Non-goals: adding `parts` or `may-panic` fields to `library.toml` itself, merging per-crate `refused`/`refused-by-python` lists (multi-crate `library.toml` controls export selection directly via `exports`, whereas `refused` exists for single-crate example manifests like `boundary`), changing single-crate `snek.toml` strictness, or waiting for [`mir2rs-on-rattle-ir.md`](/quest/m13/mir2rs-on-rattle-ir.md).

## Plan

Each listed crate owns its `[ffi] parts` and `may-panic` metadata in its own `snek.toml`; a `library.toml` must never silently drop or override them.

1. **Expose resolved crate folders from `mir2rs::Library`**
   - Decided 2026-12-27 (afk, /quest-afk): Expose the resolved crate-name -> folder mapping (e.g. `pub crate_folders: BTreeMap<String, PathBuf>` or equivalent field/accessor) on `mir2rs::Library` ([`mir2rs/src/library.rs:47-58`](/mir2rs/src/library.rs#L47-L58)), populated in both `Library::of_crate` and `Library::of_several` ([`mir2rs/src/library.rs:110-147`](/mir2rs/src/library.rs#L110-L147)) for every crate listed in `library.toml` — including listed dependency crates without their own `mir/rpkg.sha256` such as `session_edge` in [`snek-ffi/replay/sessions/library.toml`](/snek-ffi/replay/sessions/library.toml). This keeps `library.toml`/`crates_dir` discovery in one place instead of duplicating it in `snek-ffi/src/package.rs`. (Alternatives rejected: re-parsing `library.toml` and re-discovering `crates_dir` inside `snek-ffi/src/package.rs`, which risks path-resolution drift; adding `parts` directly to `library.toml`, which duplicates per-crate invariants and violates single-source-of-truth precedence.)

2. **Merge `[ffi] parts` and `may-panic` in `snek-ffi/src/package.rs::read_with`**
   - Decided 2026-12-27 (afk, /quest-afk): In `read_with` ([`snek-ffi/src/package.rs:83-114`](/snek-ffi/src/package.rs#L83-L114)), when reading a `library.toml` folder, iterate over every listed crate's resolved folder and read its `snek.toml` `[ffi]` section:
     - Merge `parts` entries with explicit conflict detection: if two crates declare different `parts` values for the same type path, fail loudly naming both crates, their `snek.toml` metadata source, and the conflicting type path.
     - OR-merge `may_panic` across all listed crates (`may_panic |= crate_ffi.may_panic`) instead of reading only the `library.toml` folder's nonexistent `snek.toml` (`snek-ffi/src/package.rs:109`), preventing multi-crate libraries over a `may-panic = true` crate from emitting `#![never_panics]` and failing to prove in Rattle.
     - If an exported borrowed private-field type belongs to an unlisted transitive dependency crate (so its crate was not listed in `library.toml`), either resolve its crate's `snek.toml` if unambiguous or fail with a clear diagnostic naming the owning crate and its `snek.toml` metadata source rather than a misleading "add `from_parts`/`into_parts` and `parts`" message.
     - (Alternatives rejected: silently letting last-crate-win on `parts` conflicts; ignoring `may-panic` until a separate issue.)

3. **Preserve strict single-crate validation while allowing subsetted `library.toml` exports**
   - Decided 2026-12-27 (afk, /quest-afk): Keep the existing strict unknown-`parts` check (`snek-ffi/src/package.rs:98-102`) unchanged in single-crate `snek.toml` mode so typos still fail immediately. In `library.toml` mode, a library may export only a subset of a crate's items (e.g. `exports = ["kept::cases::sum"]` or `Page::new` without `Reader`), so filter merged `parts` to types present in `sources.types` (or validate each crate's `parts` against its own interface before filtering to exported types) so subsetted exports do not trigger false unknown-`parts` errors while every generated binding (`Caller::C`, `Caller::Python`, `Caller::JavaScript`) sees the exact same resolved `sources.parts` and `may_panic`. (Alternatives rejected: disabling unknown-`parts` checking in single-crate mode; requiring every `library.toml` to export every `parts` type of every listed crate.)

4. **Tests and verification**
   - Add unit/integration tests in `snek-ffi` using temporary `library.toml` fixtures pointing at existing MIR-backed crates ([`rattle/kept`](/rattle/kept) with `[ffi] parts = { "kept::cases::Reader" = "u8" }` + [`rattle/slab`](/rattle/slab) without `parts` — no new Rattle proofs needed):
     1. Multi-crate library combining `kept` + `slab` resolves `Reader`'s `parts` and generates C (`snek_ffi::crossing`, covering C/C++/Go/Swift's shared path) and Python (`python::crossing`) glue cleanly.
     2. Subsetted `library.toml` export from `kept` + `slab` omitting `Reader` succeeds without a spurious unknown-`parts` error.
     3. Conflicting `parts` declarations for the same type across two crates fail loudly naming both crates and the type path.
     4. `may-panic = true` on a listed crate propagates to `Library::may_panic` in `library.toml` mode.
     5. Single-crate unknown-`parts` refusal and existing multi-crate libraries (`ffi/`, `snek-ffi/replay/sessions/`) remain unchanged.
   - Verify with `cargo test -p snek-ffi -p mir2rs` and `just ci` (`nix develop --command quest gate just ci`).
   - **Trust base:** `mir2rs` and `snek-ffi` are Rust code generators; this change is **tested** (the generated Rattle glue for any concrete crate is still checked by Rattle when proved).

## Closes

- https://github.com/kixel-ai/rattle2/issues/528

## Related

- [mir2rs-on-rattle-ir.md](/quest/m13/mir2rs-on-rattle-ir.md) - future `snek-ffi` / `mir2rs` decoupling (not a blocker)
