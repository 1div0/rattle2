# [M] Extract canonical manifest and library loader and sever mir2wasmgc from snek-ffi

## Goal

Eliminate the four duplicated `snek.toml` parsers, duplicate `library.toml` + crate-tree loaders, and the `#[cfg(feature = "llvm")]` `[c.python]` validation hole by extracting a single zero-backend-dependency manifest & library-spec crate (`snek-manifest`), and sever [`mir2wasmgc`](/mir2wasmgc/Cargo.toml)'s Cargo dependency on [`snek-ffi`](/snek-ffi/Cargo.toml) (and transitively `mir2llvm`, `mir2rs`, and C/C++/Go/Swift/Python generators) by moving the shared TypeScript `.d.ts` generator ([`snek-ffi/src/typescript.rs`](/snek-ffi/src/typescript.rs)) to a backend-free leaf crate.

Non-goals: changing the on-disk `snek.toml` or `library.toml` syntax for users, porting `snek`'s planner or scheduler out of `snek`, or changing the generated `.d.ts` API surface (settled in [`ffi-node-and-react-native.md`](/quest/m13/ffi-node-and-react-native.md) and [`wasmgc-subtype-enums.md`](/quest/m14/wasmgc-subtype-enums.md)).

Proven vs tested: Rattle proves 64-bit MIR; manifest parsing, library assembly, and `.d.ts` emission are **tested** only.

## Plan

### Current structural duplication and dependency inversion

1. **Four independent `snek.toml` parsers + ad-hoc directory crawlers:**
   - [`snek/src/manifest.rs`](/snek/src/manifest.rs) holds the authoritative `Root` and `Entry` structs with `#[serde(deny_unknown_fields)]`, except `C::python` splits across `#[cfg(feature = "llvm")]` (`Option<mir2llvm::python::Extension>`) and `#[cfg(not(feature = "llvm"))]` (`Option<toml::Value>`). Core `snek` invocations built with `--no-default-features` (as in [`rattle/snek.sh`](/rattle/snek.sh)) therefore skip schema validation of `[c.python]` entirely.
   - [`mir2rs/src/config.rs`](/mir2rs/src/config.rs) defines its own partial `Root`/`Manifest`/`Config` structs and re-implements repository-root discovery (`root()`) and recursive crate-tree walking (`crates()`, `named()`), ignoring root `skipped` and `[external]`.
   - [`mir2rs/src/library.rs`](/mir2rs/src/library.rs) owns `library.toml` parsing and multi-crate `Package::join` assembly, which forced `snek-ffi` to depend on `mir2rs` (and moving `Library::read` into `snek/src/ffi.rs` in [`mir2rs-on-rattle-ir.md`](/quest/m13/mir2rs-on-rattle-ir.md) would still leave `library.toml` duplicated between `mir2rs` and `snek`).
   - [`mir2wasmgc/src/config.rs`](/mir2wasmgc/src/config.rs) and [`snek-ffi/src/package.rs`](/snek-ffi/src/package.rs) each parse partial `[rs]`/`[js]`/`[ffi]` views of `snek.toml` again.
2. **Backend dependency inversion (`mir2wasmgc -> snek-ffi -> mir2llvm + mir2rs`):**
   - [`mir2wasmgc/Cargo.toml`](/mir2wasmgc/Cargo.toml) depends on `snek-ffi` solely for [`snek-ffi/src/typescript.rs`](/snek-ffi/src/typescript.rs) (called only by [`mir2wasmgc/src/typescript.rs`](/mir2wasmgc/src/typescript.rs) and [`mir2wasmgc/src/package.rs`](/mir2wasmgc/src/package.rs)), even though `snek-ffi/src/typescript.rs` depends only on `serde` and `std` and has zero internal callers in `snek-ffi` today (Node/RN in [`ffi-node-and-react-native.md`](/quest/m13/ffi-node-and-react-native.md) will also consume it).

### Implementation

1. **Create a zero-backend-dep `snek-manifest` workspace crate (`no_std` + `alloc` core with a `std` feature for filesystem/package loading via `rattle-ir`):**
   - Move canonical `snek.toml` schema types (`Root`, `Entry`, `Rs`, `C`, `Js`, `Ffi`, `Foreign`, `Oracle`, `External`, `Bench`, `Runner`, etc.) from [`snek/src/manifest.rs`](/snek/src/manifest.rs) into `snek-manifest`, preserving `no_std`/`alloc` compatibility for `snek`'s library kernel.
   - Move the pure-data `[c.python]` schema types (`Extension`, `Method`, `Class`, `Exception`, `Passes`) out of [`mir2llvm/src/python.rs`](/mir2llvm/src/python.rs) into `snek-manifest`, re-exporting them from `mir2llvm::python`, and delete the `#[cfg(feature = "llvm")]` / `#[cfg(not(feature = "llvm"))]` split on `C::python` so every `snek` build strictly validates `[c.python]`.
   - Move `library.toml` parsing, repo-root discovery, crate-folder lookup (honoring `crates_dir`, `skipped`, and `[external]`), and multi-crate `Package` joining into `snek-manifest`'s `std` loader module, deleting [`mir2rs/src/config.rs`](/mir2rs/src/config.rs)'s duplicate manifest/walker, [`mir2rs/src/library.rs`](/mir2rs/src/library.rs)'s `Manifest`/`Listed` parser, [`mir2wasmgc/src/config.rs`](/mir2wasmgc/src/config.rs)'s partial `Manifest`, and [`snek-ffi/src/package.rs`](/snek-ffi/src/package.rs)'s `[ffi]` parser.
2. **Extract [`snek-ffi/src/typescript.rs`](/snek-ffi/src/typescript.rs) into a dedicated zero-backend-dep `snek-ts` leaf crate:**
   - Move `snek-ffi/src/typescript.rs` and its unit tests into a new `snek-ts` crate depending only on `serde` and `std` (chosen over placing it in `rattle-lower` so `.d.ts` formatting edits never rebuild `mir2llvm` or `mir2rs`).
   - Depend on `snek-ts` from both [`mir2wasmgc/Cargo.toml`](/mir2wasmgc/Cargo.toml) and [`snek-ffi/Cargo.toml`](/snek-ffi/Cargo.toml) (for Node and React Native), remove `snek-ffi` from `mir2wasmgc/Cargo.toml`, and update [`quest.toml`](/quest.toml) test input lists so edits to `mir2llvm` or `snek-ffi` C/Python/Go/Swift generators no longer invalidate `mir2wasmgc`.

### Checks

- Verify `cargo tree -p mir2wasmgc` contains no `snek-ffi`, `mir2llvm`, or `mir2rs` edge.
- Add unit tests confirming `snek` built with `--no-default-features` rejects malformed `[c.python]` entries in `snek.toml` instead of accepting arbitrary `toml::Value`.
- Run `just ci` / `quest test` across `snek`, `mir2rs`, `mir2llvm`, `mir2wasmgc`, and `snek-ffi`.

## Related

- [Migrate mir2rs onto rattle-ir's LoweredUnit and sever snek-ffi's mir2rs dependency](/quest/m13/mir2rs-on-rattle-ir.md) - drops `snek-ffi`'s `mir2rs` dependency; `snek-manifest` prevents duplicating `library.toml` across `mir2rs` and `snek`
- [Node and React Native by snek ffi](/quest/m13/ffi-node-and-react-native.md) - co-consumer of the shared TypeScript `.d.ts` generator
- [Wrap and verify MoQ's proven cores for the web](/quest/m14/web-cores.md) - consumer of `mir2wasmgc` TypeScript output

## Hosts

- linux - runs Rust/WasmGC/FFI test suites from committed/fetched MIR (`azure-arm`, `fedora`, or `desktop`)
