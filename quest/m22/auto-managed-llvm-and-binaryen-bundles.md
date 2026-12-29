# [M] Auto-managed LLVM 23 and Binaryen 133 tool bundles

## Goal

Make `snek c`, `snek js`, `snek ffi pack`, and ARM64 hosted executable builds (`snek prove --executable`, `--o3`, `--tests`, `--unproved`, `snek bench`) work out of the box outside Nix on `x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, and `x86_64-windows`, by building minimal stripped LLVM 23 + Binaryen 133 tool bundles in CI and having `snek` automatically download, SHA-256-verify, and cache them in `~/.cache/snek/tools/` whenever compatible tools are not already on `PATH`.

Non-goals: publishing the initial bundles to `https://snek.kixel.me/mir` or committing their hashes in `snek.toml` (handled in [`publish-tools-bundles-and-mir-cutover.md`](/quest/m22/publish-tools-bundles-and-mir-cutover.md)), replacing the Nix dev shell's pinned tools (which stay zero-download when already on `PATH`), or claiming any proof over LLVM or Binaryen.

## Plan

- **Exact tool inventory (17 tools + clang resource headers + licenses):**
  - LLVM 23 binaries required across [`mir2llvm`](/mir2llvm/src/tools.rs), [`mir2llvm/src/library.rs`](/mir2llvm/src/library.rs), [`mir2llvm/src/system.rs`](/mir2llvm/src/system.rs), [`mir2llvm/src/whole.rs`](/mir2llvm/src/whole.rs), [`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs), and [`snek/src/ffi/pack/native.rs`](/snek/src/ffi/pack/native.rs): `clang`, `opt`, `llc`, `llvm-link`, `llvm-ar`, `llvm-nm`, `llvm-readobj`, `llvm-dlltool`, `llvm-lto2`, `llvm-objcopy`, `llvm-strip`, `dsymutil`, `ld.lld`, `ld64.lld`, `lld-link`, `wasm-ld` (with `.exe` on Windows, using symlinks/hardlinks where `lld` or `llvm-*` are multicall aliases).
  - Clang builtin headers (`lib/clang/23/include`, needed by `-nostdlibinc` / `-ffreestanding` runtime compilation), any required shared runtime libraries (`libLLVM*` / `libclang-cpp*` if dynamically linked), and Binaryen 133's `wasm-opt` (passing [`mir2llvm/src/web/package.rs`](/mir2llvm/src/web/package.rs)'s `wasm-opt version 133` check), plus LLVM Apache-2.0-with-LLVM-exception and Binaryen Apache-2.0 license files.
- **Bundle builder script & `.github/workflows/tools-bundle.yml`:**
  - Manual `workflow_dispatch` workflow building `tools-<platform>-<sha256>.tar.zst` (reproducible tar flags, deterministic permissions/mtime, zstd level 19) for all 4 platforms:
    - `x86_64-linux`, `aarch64-linux`, `x86_64-windows`: download pinned `llvm/llvm-project` `llvmorg-23.1.8` (or latest pinned 23.1.x) and `WebAssembly/binaryen` `version_133` release archives, verify their upstream checksums, extract strictly the 17 tools + `lib/clang/23/include` + required shared libs, verify relocatability (`ldd` on Linux has only baseline glibc/libstdc++/libm/libz/libpthread; no hardcoded `/nix/store` or runner paths), and smoke-test every tool's `--version`.
    - `aarch64-darwin` (no official upstream LLVM 23 macOS tarball): build a trimmed LLVM 23 (`LLVM_TARGETS_TO_BUILD="AArch64;X86;WebAssembly"`, `LLVM_ENABLE_PROJECTS="clang;lld"`, only the 16 required LLVM targets/tools, `CMAKE_BUILD_TYPE=Release`) + unpack official `binaryen-version_133-arm64-macos.tar.gz` on `macos-15`, rewrite any dylib install names/rpaths to `@loader_path/../lib`, verify with `otool -L` that zero `/opt/homebrew`, `/usr/local`, or `/nix/store` paths remain, and ad-hoc codesign Mach-O binaries.
  - Optional `upload` boolean input on `main` (using the `mir-write` / `publish` R2 credentials) to PUT `tools-<sha256>.tar.zst` create-only to the MIR R2 bucket and print the exact `[tools.hosts.<platform>]` TOML snippet to paste into `snek.toml`.
- **`snek` manifest schema & auto-managed cache:**
  - Add optional `[tools]` / `[tools.hosts.<platform>]` (`sha256 = "<hex>"`) support to [`snek/src/manifest.rs`](/snek/src/manifest.rs) and [`snek/src/repo.rs`](/snek/src/repo.rs), embedded via `snek/build.rs` like `[rattle.hosts]`. Keep `[tools]` optional so external repos without `[tools]` inherit `snek`'s bundled pins automatically.
  - Add a `snek/src/tools_bundle.rs` module:
    - Probe whether required tools are already present and version-compatible on `PATH` (LLVM 23 for LLVM commands, Binaryen 133 for `snek js` / web pack). If already satisfied (e.g. inside `nix develop`), use them directly with zero network access.
    - Otherwise, if `[tools.hosts.<host>]` is pinned and `SNEK_NO_DOWNLOAD` is not truthy, fetch `<mir_url>/tools-<sha256>.tar.zst` over HTTPS via [`snek/src/http.rs`](/snek/src/http.rs), verify SHA-256 fail-closed before unpacking, atomically install read-only under `~/.cache/snek/tools/<sha256>/`, and wire the unpacked `bin/` directory into `mir2llvm`'s tool lookup (prepending to child `PATH` and setting `MIR2LLVM_CLANG` to the bundled `clang` so host `clang` wrappers never leak). Never mutate the caller's shell.
    - Add `snek toolchain --llvm` (fetch/verify tools bundle only) and `snek toolchain --all` (fetch Rattle + runner + LLVM/Binaryen bundle) so CI/containers can pre-warm explicitly.
    - Register `~/.cache/snek/tools/` with `snek cache prune` age-based cleanup (sparing the active pinned hash, matching toolchain expiry rules in [`snek/src/store.rs`](/snek/src/store.rs)).
    - Fail closed with an actionable message if offline (`SNEK_NO_DOWNLOAD=1`), hash mismatches, or host has no pinned tools bundle.
- **Verification (tested only; Rattle proofs stop at 64-bit MIR):**
  - Unit tests in `snek` for `[tools.hosts]` parsing, SHA-256 mismatch rejection, `PATH`-first zero-download precedence, `SNEK_NO_DOWNLOAD=1` refusal, and cache pruning of stale tool bundles.
  - Local end-to-end test constructing a fake/local `tools-<sha>.tar.zst` over loopback HTTP, running with an empty `PATH` (no Nix LLVM/Binaryen), and confirming `snek` downloads, verifies, unpacks, and invokes the cached tools cleanly.

## Related

- [Standalone `snek toolchain` and `snek init` project scaffolding](/quest/m22/standalone-toolchain-and-init.md) - sibling `snek toolchain` UX
- [Publish LLVM/Binaryen tool bundles and cut over `mir_url` to `snek.kixel.me/mir`](/quest/m22/publish-tools-bundles-and-mir-cutover.md) - runs `tools-bundle.yml` and commits `[tools.hosts]` hashes into `snek.toml`
