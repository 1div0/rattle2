# [S] Support thread-locals in mir2llvm Android and Windows shared libraries

## Goal

Lift [`mir2llvm`](/mir2llvm)'s thread-local storage (TLS) restriction on Android (`AndroidX64`, `AndroidArm64`) and Windows (`WindowsX64`, `WindowsArm64`) shared libraries — currently refused at link time because [`mir2llvm/src/system.rs`](/mir2llvm/src/system.rs) only allows Linux (`__tls_get_addr`) and Apple (`_tlv_bootstrap`) TLS symbols (documented in [`docs/mir2llvm.md`](/docs/mir2llvm.md#every-platform)) — so pure-Rattle and foreign-driver `snek ffi` libraries using thread-locals build and run cleanly across all seven native languages and target platforms.

Non-goals: supporting thread-locals with `Drop` in non-hosted shared libraries (`mir2llvm/src/emit.rs` `check_whole` keeps refusing `os::thread_local::REGISTERED` because host C threads do not run `os::thread_local::destroy_all`), adding TLS to `wasm32` (single-threaded modules already emit non-TLS globals), linking companion foreign Rust `staticlib` drivers (handled in parallel by [`/quest/m18/ffi-foreign-drivers.md`](/quest/m18/ffi-foreign-drivers.md)), or claiming MIR proofs over LLVM TLS lowering or platform dynamic loaders.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`): ✅ split Android/Windows TLS lowering out of [`/quest/m18/ffi-foreign-drivers.md`](/quest/m18/ffi-foreign-drivers.md) into this standalone `[S]` quest so it runs in parallel immediately ahead of `retire-moq-auth` (rejected: leaving Android/Windows TLS bundled inside a monolithic `[L]` foreign-driver quest).

1. **Android (`AndroidX64`, `AndroidArm64`) TLS lowering and linking ([`mir2llvm/src/target.rs`](/mir2llvm/src/target.rs), [`mir2llvm/src/system.rs`](/mir2llvm/src/system.rs), [`mir2llvm/src/library.rs`](/mir2llvm/src/library.rs)):**
   - Inspect what LLVM emits for `thread_local global` in [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs) and [`mir2llvm/src/units.rs`](/mir2llvm/src/units.rs) on `Target::AndroidX64` and `Target::AndroidArm64` (preserving Android API 26+ compatibility required by `m18`: check whether `android24`/`android26` emits emulated TLS `__emutls_get_address` or native ELF TLS, and wire the exact Android runtime/symbol support cleanly without weakening `system.rs`'s explicit allowlist).
   - Keep `ANDROID_PAGE` 16 KiB page alignment (`-zmax-page-size`) intact for Google Play compatibility.

2. **Windows (`WindowsX64`, `WindowsArm64`) TLS lowering and linking ([`mir2llvm/src/system.rs`](/mir2llvm/src/system.rs), [`mir2llvm/src/library.rs`](/mir2llvm/src/library.rs)):**
   - Support LLVM's MSVC PE/COFF implicit TLS (`_tls_index`, `_tls_array`, `.tls$` section / PE TLS directory) in `mir2llvm`'s `lld-link` library link path for `WindowsX64` and `WindowsArm64` (ensuring DLL-safe TLS initialization and verifying no unlisted system symbols leak in).
   - Keep `check_whole` in [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs) refusing `os::thread_local::REGISTERED` (destructors on C threads) on all non-hosted targets.

3. **Verification (proven vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged.
   - **Tested only:**
     - Extend [`mir2llvm/tests/local.mir`](/mir2llvm/tests/local.mir) and cross-target shared-library link tests in `mir2llvm/tests/` to compile and link a thread-local-bearing library for `AndroidX64`, `AndroidArm64`, `WindowsX64`, and `WindowsArm64` (plus a negative test confirming thread-locals with `Drop` remain refused on all non-hosted targets).
     - Run multi-thread isolation tests on Android (via the Android ARM64 emulator / Bionic loader where available in `just platforms`) and verify Windows PE TLS directory/symbols in linked `.dll` outputs.
     - Update [`docs/mir2llvm.md`](/docs/mir2llvm.md#every-platform) to remove the Android/Windows TLS refusal note and run `just ci`.

## Related

- [Link foreign Rust staticlib drivers behind Rattle FFI facades in snek ffi](/quest/m18/ffi-foreign-drivers.md) - parallel `m18` quest whose foreign drivers and facades may use TLS on Android and Windows
- [Replace 0.23 rust2-wasm and rust2-ffi plans with rattle2](https://github.com/moq-dev/moq/issues/13782) - downstream `moq-ffi` cutover

## Hosts

- linux - builds and link-tests Android and Windows cross-target shared libraries via `ld.lld` and `lld-link`
