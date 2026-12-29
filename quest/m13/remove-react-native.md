# [S] Remove React Native target from snek ffi, snek c, and docs

## Goal

Enforce [`VISION.md`](/VISION.md) ("Anti-goals: ... Dart, C#, and React Native are dropped") by removing React Native code generation, linking, packaging, tests, documentation, and quest references across `snek-ffi`, `snek`, `ffi/release`, `docs/`, `quest.toml`, and `quest/`.

Non-goals: removing Node/Bun/Deno support (`--lang node` / `snek c --node`), modifying [`rattle/napi_raw`](/rattle/napi_raw) or `*_node` crates used by Node/Bun/Deno, or dropping any of the remaining seven native languages (C, C++, Python, Kotlin, Swift, Go, Node).

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Enforce [`VISION.md`](/VISION.md) and remove React Native from `snek-ffi`, `snek c`/`ffi`/`pack`, `m13`, `m18`, and `m20` so seven native languages (C, C++, Python, Kotlin, Swift, Go, Node) remain alongside Web (`snek js`) (rejected: keeping React Native and editing `VISION.md` Anti-goals).

Implementation steps:

1. **Remove React Native generators, JSI C++ shim, and templates from `snek-ffi`:**
   - Delete [`snek-ffi/src/native/react.rs`](/snek-ffi/src/native/react.rs) and the `snek-ffi/src/native/react/` template tree (including the 644-line [`snek_jsi.hpp`](/snek-ffi/src/native/react/cpp/snek_jsi.hpp) TurboModule/JSI bridge).
   - Remove React Native exports, `Host::Program`-only RN paths, and tests from [`snek-ffi/src/native.rs`](/snek-ffi/src/native.rs), [`snek-ffi/src/lib.rs`](/snek-ffi/src/lib.rs), and `snek-ffi/javascript/` or `snek-ffi/react-native/` test harnesses if present. Keep `mir2llvm::node::Host::Program` only if Node static embedding still uses it; otherwise simplify [`mir2llvm/src/node.rs`](/mir2llvm/src/node.rs) too.

2. **Remove CLI flags and packaging targets from `snek` and `ffi/release`:**
   - Remove `Language::ReactNative` from [`snek/src/ffi.rs`](/snek/src/ffi.rs) and [`snek/src/ffi/pack.rs`](/snek/src/ffi/pack.rs), and `--react-native` from [`snek/src/c.rs`](/snek/src/c.rs).
   - Remove `"react-native"` packaging logic and tests from [`ffi/release/package.py`](/ffi/release/package.py) (or the pure-Rust packer if [`pure-rust-snek-ffi-pack.md`](/quest/m20/pure-rust-snek-ffi-pack.md) lands first), `ffi/release/reproduce.sh`, `ffi/release/consume.sh`, and `ffi/release/test_package.py`.
   - Remove React Native recipes/references from `just/ffi.just` and `quest.toml`.

3. **Update docs and active quests:**
   - Update [`docs/snek-ffi.md`](/docs/snek-ffi.md), [`docs/development.md`](/docs/development.md), [`quest/m13/README.md`](/quest/m13/README.md), [`quest/m18/README.md`](/quest/m18/README.md), [`quest/m18/ffi-async-and-fork.md`](/quest/m18/ffi-async-and-fork.md), [`quest/m18/ffi-foreign-drivers.md`](/quest/m18/ffi-foreign-drivers.md), and [`quest/m20/snek-ffi-publish.md`](/quest/m20/snek-ffi-publish.md) to reflect seven native languages (C, C++, Python, Kotlin, Swift, Go, Node) + Web.
   - Verify with `just docs`, `quest check`, and `just ci` (Node, Bun, Deno, and `snek ffi pack` tests stay green).

4. **Proven vs tested:** Rattle's 64-bit MIR proofs are unchanged; removing React Native affects only tested FFI codegen, packaging, and docs.

## Related

- [Rewrite snek ffi pack in pure Rust and make it standalone in external repos](/quest/m20/pure-rust-snek-ffi-pack.md) - sibling cleanup removing Python packaging script
- [Add snek ffi publish over platform CLIs](/quest/m20/snek-ffi-publish.md) - drops `react-native` from publish targets
- [Async tasks, cancellation dispatch, and fork safety in snek ffi](/quest/m18/ffi-async-and-fork.md) - drops `react-native` from `m18` scope
