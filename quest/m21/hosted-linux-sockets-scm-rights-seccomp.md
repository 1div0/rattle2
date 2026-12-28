# [M] Add Linux sockets, SCM_RIGHTS, and seccomp to mir2llvm hosted runtime

## Goal

Add the missing Linux socket, ancillary control-message, and sandboxing syscall foundation (`socket`, `socketpair`, `bind`, `setsockopt`, `getsockopt`, `sendmsg`, `recvmsg` with `SCM_RIGHTS` + `MSG_CMSG_CLOEXEC`, plus `seccomp`/`prctl`) to [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs) and [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c) with x86-64↔aarch64 ABI/constant translation and `Target::MacArm64` translation-time refusal, verified on real `x86_64-linux` and `aarch64-linux` hosts including `F_GETFD` `FD_CLOEXEC`, fd-leak, and sandbox-policy checks.

Non-goals: Linux `io_uring` (`io_uring_setup`, `io_uring_enter`, `io_uring_register`, ring `mmap`, cancellation, and CQ reaping — Part 2 of [#597](https://github.com/kixel-ai/rattle2/issues/597), tracked in a separate `[L]` quest that builds on this socket foundation), `std::process::Command` child-process spawning (Part 3 of [#597](https://github.com/kixel-ai/rattle2/issues/597), covered by [#603](https://github.com/kixel-ai/rattle2/pull/603)), Darwin/macOS emulation of Linux sockets or sandboxing, or claiming MIR proofs cover `hosted.c` shims or kernel behavior.

## Waiting

- kixel-ai/rattle: `quest/m1/linux-cmsg-and-batched-udp.md` (PR #25) and `quest/m2/linux-seccomp-and-scm-rights.md` landed and pinned in [`snek.toml`](/snek.toml). Check `kixel-ai/rattle` `main` for the merged Linux socket/cmsg/seccomp syscall definitions and verify `[rattle].commit` in [`snek.toml`](/snek.toml) pins a commit containing them.

## Plan

Decided 2026-12-28 (triage of [#597](https://github.com/kixel-ai/rattle2/issues/597)):
- ✅ Split [#597](https://github.com/kixel-ai/rattle2/issues/597) into three focused quests: Part 1 (`[M]`, this quest) for Linux sockets + `SCM_RIGHTS` + `seccomp`/`prctl`, Part 2 (`[L]`, separate quest owning `## Closes #597`) for `io_uring` built on this socket foundation, and Part 3 for `std::process::Command` (already in [#603](https://github.com/kixel-ai/rattle2/pull/603)) (rejected: one monolithic `[L]`/`[XL]` hosted-runtime quest conflating fd-passing, `io_uring` ring `mmap`/cancellation lifecycle, and child-process spawning).
- ✅ Refuse all Linux-only socket, `SCM_RIGHTS`, and `seccomp`/`prctl` syscalls at translation time on `Target::MacArm64`, matching `pipe2` at [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L97-L99) (rejected: emitting runtime `-ENOSYS` stubs that defer failure until execution, or partial Darwin emulation with mismatched kernel semantics).

Current baseline on `main`:
- [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L20-L29) accepts `LinuxX64`, `LinuxArm64`, and `MacArm64`.
- [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L61-L88) defines `CALLS` with only 25 file, pipe, clock, and affinity syscalls — zero socket, networking, `cmsg`, or `seccomp` syscalls.
- [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L91-L115) dispatches `hosted_system_call` and establishes the `Target::MacArm64` translation-time refusal pattern for Linux-only syscalls (`pipe2` at lines 97–99).
- [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c#L409-L504) implements the Linux syscall shims (`mir2llvm_sys_pipe2` at lines 438–444 rejects unknown flag bits with `-EINVAL` before translating x86-64 `O_DIRECT`; `open_flags` at lines 486–493 translates x86-64 `O_*` flags to host constants).
- [`mir2llvm/tests/hosted/README.md`](/mir2llvm/tests/hosted/README.md) documents that the pinned Rattle library uses Linux x86-64 syscall constants and layouts throughout (line 10), and its [Verification](/mir2llvm/tests/hosted/README.md#verification) section (line 18) marks the boundary: Rattle's proofs end at MIR; translation and `hosted.c` are tested only.

Implementation steps:

- **MIR syscall dispatch & target refusal ([`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs)):**
  - Add the exact scalar signatures exported by the pinned `kixel-ai/rattle` stdlib for `socket`, `socketpair`, `bind`, `setsockopt`, `getsockopt`, `sendmsg`, `recvmsg`, `seccomp`, and `prctl` to `CALLS`.
  - Refuse every one of these Linux-only syscalls at translation time when `self.code.options.target == Target::MacArm64`, naming the syscall (matching `pipe2`). Never emit LLVM IR for an unsupported target or mismatched operand signature.
- **Linux C syscall shims & x86-64↔aarch64 ABI translation ([`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c)):**
  - Implement `mir2llvm_sys_{socket,socketpair,bind,setsockopt,getsockopt,sendmsg,recvmsg,seccomp,prctl}` in the Linux `#else` section of [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c#L409-L504), returning raw negative `-errno` via `result(...)`.
  - Translate x86-64 constants and struct layouts cleanly for `aarch64-linux` (`SOCK_*`, `SOL_*`, `SO_*`, `MSG_*` including `MSG_CMSG_CLOEXEC`, `SCM_RIGHTS`, `msghdr`/`cmsghdr`, `sockaddr_*`, `prctl` options, and `seccomp` operations/flags/`sock_fprog`), rejecting unknown or untranslatable flag bits with `-EINVAL` rather than passing raw x86-64 bits to an `aarch64` kernel.
  - Never silently emulate unsupported kernel features (such as missing `seccomp` modes or socket options): pass through kernel `-ENOSYS`, `-EINVAL`, and `-EPERM` unchanged so callers can feature-probe and fail closed.
- **Verification (proven vs tested):**
  - **Proven:** 64-bit Rattle MIR buffer/fd ownership and syscall contracts in the pinned `kixel-ai/rattle` stdlib and proved caller crates. MIR ownership proofs remain strictly separate from `mir2llvm` translation and `hosted.c` behavior.
  - **Tested only:**
    1. **Translation & refusal ([`mir2llvm/tests/hosted/translate.rs`](/mir2llvm/tests/hosted/translate.rs)):** verify LLVM IR emission for every new syscall on `LinuxX64` and `LinuxArm64`, operand-mismatch rejection, and translation-time refusal on `MacArm64`.
    2. **C ABI & kernel behavior ([`mir2llvm/tests/hosted/test.c`](/mir2llvm/tests/hosted/test.c)):** run on real `x86_64-linux` and `aarch64-linux` hosts (plain and ASan/UBSan via `just llvm hosted`):
       - `AF_UNIX` `socketpair` + `sendmsg`/`recvmsg` `SCM_RIGHTS` fd-passing with `MSG_CMSG_CLOEXEC`, checking `fcntl(fd, F_GETFD)` has `FD_CLOEXEC` set on every received fd and verifying zero fd leaks across normal delivery, `MSG_CTRUNC` truncation, and error paths.
       - `socket`, `bind`, `setsockopt`, and `getsockopt` option/flag round-trips on both architectures, including unknown-flag `-EINVAL` rejection and raw kernel error passthrough.
       - `prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0)` + `seccomp(SECCOMP_SET_MODE_FILTER, ...)` in a forked child test verifying sandbox policy enforcement (allowed syscall succeeds; denied syscall returns the configured `-EPERM`/`-ENOSYS` errno).
    3. **Full suite:** update [`mir2llvm/tests/hosted/README.md`](/mir2llvm/tests/hosted/README.md) with the expanded call count and Linux-only scope, and run `just ci` on both `x86_64-linux` and `aarch64-linux`.

## Related

- [mir2llvm: hosted Linux runtime support for io_uring, SCM_RIGHTS, and std::process::Command](https://github.com/kixel-ai/rattle2/issues/597) - Part 1 of 3 (`io_uring` Part 2 owns `## Closes`; `std::process::Command` Part 3 is in [#603](https://github.com/kixel-ai/rattle2/pull/603))
- [Run child processes in mir2llvm's hosted runtime](https://github.com/kixel-ai/rattle2/pull/603) - Part 3 of #597 (`std::process::Command`)

## Hosts

- linux
- x86_64 - verifies native x86-64 Linux hosted runtime, `SCM_RIGHTS` `FD_CLOEXEC`, and `seccomp` tests
- aarch64 - verifies x86-64↔aarch64 constant/struct translation and hosted runtime tests on real ARM64 Linux
