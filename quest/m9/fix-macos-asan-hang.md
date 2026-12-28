# [S] Fix macOS 27 AddressSanitizer hang in snek test

## Goal

Unblock `just ci` and [`.githooks/pre-push`](/.githooks/pre-push) on macOS 27 (`mini`, ARM64) by diagnosing which AddressSanitizer runtime `snek test --target asan` links, switching it to a working LLVM 23 runtime without silently skipping macOS ASan or breaking `mbx` C-compiler sharing, and adding a fast wall-clock-timed ASan startup probe so broken host sanitizer runtimes fail loud in seconds instead of hanging forever at 0% CPU.

Non-goals: skipping the `asan` target on macOS, disabling leak detection as a workaround, or silently diverging `rattle2`'s default `nixpkgs` from `quest/nixpkgs`.

## Plan

1. **Diagnose on `mini` first (`otool -L` and minimal `rustc -Zsanitizer=address` test)**
   - [`rust-toolchain.toml`](/rust-toolchain.toml#L2) already pins `rustc 1.100.1` (`LLVM version: 23.1.5`), whereas the default Nix shell's `cc` on Darwin is clang `21.1.8` from `quest/nixpkgs` ([`flake.nix:11-13`](/flake.nix#L11-L13), [`flake.nix:39-40`](/flake.nix#L39-L40)).
   - Before editing [`flake.nix`](/flake.nix) or `snek/src/tester/`, inspect the hanging `fanout` and `lock_free` ASan test binaries on `mini` with `otool -L`, and run a minimal `rustc -Zsanitizer=address` binary:
     - with and without `ASAN_OPTIONS=detect_leaks=1` (injected by [`snek/src/tester/environment.rs:41-47`](/snek/src/tester/environment.rs#L41-L47)), and
     - with `.#llvm`'s clang 23.1.6 ([`nix/shells/llvm.nix:6-20`](/nix/shells/llvm.nix#L6-L20)) as linker versus the default shell's `cc`.
   - Confirm whether the pre-`main` 0%-CPU hang comes from the default shell's `cc` (clang 21.1.8), from `rustc`'s own `librustc-stable_rt.asan.dylib`, or from `detect_leaks=1` on macOS 27.

2. **Apply the root-cause fix while preserving `mbx` C-compiler sharing**
   - [`flake.nix:11-13`](/flake.nix#L11-L13) intentionally follows `quest/nixpkgs` (`nixpkgs.follows = "quest/nixpkgs"`) so every repository's default dev shell shares one C compiler and `mbx` shares builds across them ([`nix/shells/default.nix`](/nix/shells/default.nix) adds only repo-specific packages).
   - Prefer routing `snek test --target asan` ([`snek/src/testing/targets.rs:258-265`](/snek/src/testing/targets.rs#L258-L265), [`snek/src/testing/targets.rs:320-321`](/snek/src/testing/targets.rs#L320-L321)) or `[tests.crates]` ([`quest.toml:1079-1155`](/quest.toml#L1079-L1155)) through `.#llvm`'s LLVM 23 toolchain on Darwin — matching the existing FFI harnesses in [`snek-ffi/programs.sh:20-25`](/snek-ffi/programs.sh#L20-L25), [`snek-ffi/python/test.sh:43-45`](/snek-ffi/python/test.sh#L43-L45), and [`snek-ffi/javascript/test.sh:85,113-114`](/snek-ffi/javascript/test.sh#L85) — or fixing the `rustc` sanitizer linker/runtime flags directly.
   - If diagnosis on `mini` shows that `quest/nixpkgs`'s default Darwin `cc` must move instead (cross-repo) or that `rattle2/flake.nix` must break `mbx` sharing, stop and escalate or file a cross-repo issue on `kixel-ai/quest` rather than silently diverging.

3. **Add a fast fail-loud ASan startup probe**
   - [`snek/src/tester/environment.rs:11,90-101`](/snek/src/tester/environment.rs#L90-L101) enforces only CPU time (`ulimit -S -t 200`), so a 0%-CPU pre-`main` sanitizer stall never terminates.
   - Before `snek test --target asan` runs crates, run a lightweight wall-clock-timed ASan startup probe (a trivial binary under a short wall-clock timeout in seconds) that records the compiler, ASan runtime, and shell versions and fails loud immediately on a hang. Keep the probe strictly as a diagnostic guard, never a silent skip.
   - Note that editing [`snek/src/tester/environment.rs`](/snek/src/tester/environment.rs) or [`snek/src/tester/attempt.rs`](/snek/src/tester/attempt.rs) hashes into `DECIDING` ([`snek/src/tester/passes.rs:18-33`](/snek/src/tester/passes.rs#L18-L33)) and invalidates the shared pass cache; keep that cache impact in mind when placing the probe.

4. **Verification on `mini` (tested only)**
   - No Rattle MIR proofs change in this quest; all verification is tested only.
   - On `mini` (macOS 27.2.1, ARM64), verify:
     - the empty C reproduction (`-fsanitize=address`) under the routed toolchain,
     - `fanout` and `lock_free` under `snek test --target asan --no-cache`,
     - that the startup probe fails loud in seconds against the broken clang 21.1.8 runtime and passes cleanly under the fixed toolchain, and
     - full `nix develop --command quest gate just ci`.

## Closes

- [AddressSanitizer of the default shell's clang hangs on macOS 27, so just ci never ends there](https://github.com/kixel-ai/rattle2/issues/599)

## Hosts

- macos - must diagnose hanging Mach-O ASan binaries and verify just ci on mini running macOS 27.2.1 ARM64
