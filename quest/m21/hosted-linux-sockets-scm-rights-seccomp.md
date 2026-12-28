# [M] Add Linux sockets, SCM_RIGHTS, and seccomp to mir2llvm hosted runtime

## Goal

Add the missing Linux socket, ancillary control-message, and sandboxing syscalls to [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs) and [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c) — covering the exact MIR syscall names exported by `std` and `kixel-ai/rattle` (`socket`, `socketpair`, `bind`, `setsockopt_reuseaddr`, `setsockopt_nodelay`, `sendmsg`, `recvmsg` with `SCM_RIGHTS` + `MSG_CMSG_CLOEXEC`, `prctl_set_no_new_privs`, `seccomp`, plus any additional `setsockopt_*`/`getsockopt_*` names added by the upstream quests) — with direct Linux `syscall(...)` passthroughs, explicit `LinuxArm64` handling for architecture-specific `seccomp` BPF filters, and `Target::MacArm64` translation-time refusal, verified on real `x86_64-linux` and `aarch64-linux` hosts including `F_GETFD` `FD_CLOEXEC`, fd-leak, and sandbox-policy checks.

Non-goals: Linux `io_uring` (`io_uring_setup`, `io_uring_enter`, `io_uring_register`, ring `mmap`, cancellation, and CQ reaping — Part 2 of [#597](https://github.com/kixel-ai/rattle2/issues/597), tracked in a separate `[L]` quest that builds on this socket foundation), `std::process::Command` child-process spawning (Part 3 of [#597](https://github.com/kixel-ai/rattle2/issues/597), covered by [#603](https://github.com/kixel-ai/rattle2/pull/603)), server/event-loop and Landlock syscalls outside #597 Part 1 (`listen`, `accept4`, `getsockname`, `ioctl_fionbio`, `sendto`, `recvfrom`, `epoll_*`, `timerfd_*`, `eventfd2`, `capset`, `landlock_*`), Darwin/macOS emulation of Linux sockets or sandboxing, or claiming MIR proofs cover `hosted.c` shims or kernel behavior.

## Waiting

- kixel-ai/rattle: `quest/m1/linux-cmsg-and-batched-udp.md` (PR #25) and `quest/m2/linux-seccomp-and-scm-rights.md` landed and pinned in [`snek.toml`](/snek.toml). Check `kixel-ai/rattle` `main` for the merged Linux socket/cmsg/seccomp syscall definitions and verify `[rattle].commit` in [`snek.toml`](/snek.toml) pins a commit containing them.

## Plan

Decided 2026-12-28 (triage of [#597](https://github.com/kixel-ai/rattle2/issues/597) and review):
- ✅ Split [#597](https://github.com/kixel-ai/rattle2/issues/597) into three focused quests: Part 1 (`[M]`, this quest) for Linux sockets + `SCM_RIGHTS` + `seccomp`/`prctl_set_no_new_privs`, Part 2 (`[L]`, separate quest owning `## Closes #597`) for `io_uring` built on this socket foundation, and Part 3 for `std::process::Command` (already in [#603](https://github.com/kixel-ai/rattle2/pull/603)) (rejected: one monolithic `[L]`/`[XL]` hosted-runtime quest conflating fd-passing, `io_uring` ring `mmap`/cancellation lifecycle, and child-process spawning).
- ✅ Refuse all Linux-only socket, `SCM_RIGHTS`, and `seccomp`/`prctl_set_no_new_privs` syscalls at translation time on `Target::MacArm64`, matching `pipe2` at [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L97-L99) (rejected: emitting runtime `-ENOSYS` stubs that defer failure until execution, or partial Darwin emulation with mismatched kernel semantics).
- ✅ Refuse raw-BPF `seccomp` filter installation on `Target::LinuxArm64` at translation time unless the pinned `kixel-ai/rattle` stdlib provides a target-neutral structured allowlist that lowers per target with `AUDIT_ARCH_AARCH64` and aarch64 `SYS_*` numbers (rejected: forwarding x86-64 `AUDIT_ARCH_X86_64` / x86-64 `seccomp_data.nr` BPF bytecode to an aarch64 kernel, which either mismatches every syscall or filters unrelated syscall numbers).
- ✅ Pass Linux socket, `cmsg`/`SCM_RIGHTS`, and `prctl_set_no_new_privs` arguments directly to `syscall(SYS_..., ...)` without identity constant-translation allowlists, because `SOCK_*`, `SOL_*`, `SO_*`, `MSG_*` (including `MSG_CMSG_CLOEXEC`), `SCM_RIGHTS`, `msghdr`/`cmsghdr`, `sockaddr_*`, and `PR_SET_NO_NEW_PRIVS` share identical values and 64-bit layouts on x86-64 and aarch64 Linux (rejected: maintaining manual allowlists in `hosted.c` that would return `-EINVAL` for valid/probed kernel options instead of passing raw kernel `-ENOSYS`/`-ENOPROTOOPT`/`-EINVAL` through).

Current baseline on `main`:
- [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L20-L29) accepts `LinuxX64`, `LinuxArm64`, and `MacArm64`.
- [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L61-L88) defines `CALLS` with only 25 file, pipe, clock, and affinity syscalls — zero socket, networking, `cmsg`, or `seccomp` syscalls.
- [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L91-L115) dispatches `hosted_system_call` by exact MIR syscall name and establishes the `Target::MacArm64` translation-time refusal pattern for Linux-only syscalls (`pipe2` at lines 97–99).
- Rattle's `std` names option and prctl syscalls individually rather than generically: see `setsockopt_reuseaddr` in [`rattle/native_relay/specs/Allows.antt`](/rattle/native_relay/specs/Allows.antt#L13), `setsockopt_nodelay` and `sendmsg` in [`rattle/native_relay/specs/Lib.antt`](/rattle/native_relay/specs/Lib.antt#L21), and `prctl_set_no_new_privs` in [`rattle/lockdown/specs/Claims.antt`](/rattle/lockdown/specs/Claims.antt#L17).
- [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c#L409-L504) implements the Linux syscall shims (`mir2llvm_sys_statx` at lines 468–472 is a direct `syscall(...)` passthrough where x86-64 and aarch64 layouts match; `mir2llvm_sys_mkdir` at lines 431–434 invokes `SYS_mkdirat`; `fstat`/`lstat`/`newfstatat` call libc wrappers; `mir2llvm_spawn` uses pthreads).
- [`mir2llvm/tests/hosted/README.md`](/mir2llvm/tests/hosted/README.md) documents that the pinned Rattle library uses Linux x86-64 syscall constants and layouts throughout (line 10), and its [Verification](/mir2llvm/tests/hosted/README.md#verification) section (line 18) marks the boundary: Rattle's proofs end at MIR; translation and `hosted.c` are tested only.

Implementation steps:

- **MIR syscall dispatch & target refusal ([`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs)):**
  - Add the exact MIR syscall names and scalar signatures exported by the pinned `kixel-ai/rattle` stdlib to `CALLS`: existing `std` names (`socket`, `bind`, `setsockopt_reuseaddr`, `setsockopt_nodelay`, `sendmsg`, `prctl_set_no_new_privs`) plus the exact `socketpair`, `recvmsg`, `cmsg`/`SCM_RIGHTS`, `setsockopt_*`/`getsockopt_*`, and `seccomp` symbol names landed by `kixel-ai/rattle` PR #25 and `quest/m2/linux-seccomp-and-scm-rights.md`.
  - Refuse every one of these Linux-only syscalls at translation time when `self.code.options.target == Target::MacArm64`, naming the syscall (matching `pipe2`).
  - For `seccomp`: if the pinned `kixel-ai/rattle` stdlib takes a raw x86-64 BPF `sock_fprog` filter, also refuse it at translation time on `Target::LinuxArm64` (naming the syscall and target) so x86-64 `seccomp_data.nr` / `AUDIT_ARCH_X86_64` bytecode is never executed on an aarch64 kernel. Only emit `seccomp` on `LinuxArm64` if the pinned stdlib provides a target-neutral structured allowlist that lowers to `AUDIT_ARCH_AARCH64` and aarch64 `SYS_*` numbers.
- **Linux C syscall shims ([`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c)):**
  - Implement the matching `mir2llvm_sys_*` shims in the Linux `#else` section of [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c#L409-L504) as direct `result(syscall(SYS_..., ...))` passthroughs (like `mir2llvm_sys_statx`), adding `_Static_assert` checks for any assumed `msghdr`/`cmsghdr` sizes or offsets.
  - Audit every new constant/flag introduced by `kixel-ai/rattle` PR #25 and `quest/m2/linux-seccomp-and-scm-rights.md` against x86-64 vs aarch64 Linux kernel headers; translate only bits that genuinely differ between x86-64 and aarch64 (do not add identity allowlists that break kernel feature probing).
  - Never silently emulate unsupported kernel features: pass through raw kernel `-ENOSYS`, `-ENOPROTOOPT`, `-EINVAL`, and `-EPERM` unchanged so callers can feature-probe and fail closed.
  - Document in [`mir2llvm/tests/hosted/README.md`](/mir2llvm/tests/hosted/README.md) the extra syscalls the `mir2llvm` hosted runtime itself makes compared to Rattle's native x86-64 compiler (`SYS_mkdirat` in `mir2llvm_sys_mkdir`, libc `fstat`/`lstat`/`fstatat`, `mmap`/`mremap`/`munmap`, `pthread_create` (`clone`/`clone3`/`futex`) in `mir2llvm_spawn`, and `atexit`/`exit_group` teardown) so callers writing `seccomp` allowlists account for hosted-runtime syscalls.
- **Verification (proven vs tested):**
  - **Proven:** 64-bit Rattle MIR buffer/fd ownership and syscall contracts in the pinned `kixel-ai/rattle` stdlib and proved caller crates. MIR ownership proofs remain strictly separate from `mir2llvm` translation and `hosted.c` behavior.
  - **Tested only:**
    1. **Translation & refusal ([`mir2llvm/tests/hosted/translate.rs`](/mir2llvm/tests/hosted/translate.rs)):** verify LLVM IR emission for every new syscall on `LinuxX64` and `LinuxArm64` (and `LinuxArm64` translation-time refusal for raw-BPF `seccomp` if not structured), operand-mismatch rejection, and translation-time refusal on `MacArm64`.
    2. **C ABI & kernel behavior ([`mir2llvm/tests/hosted/test.c`](/mir2llvm/tests/hosted/test.c)):** run on real `x86_64-linux` and `aarch64-linux` hosts (plain and ASan/UBSan via `just llvm hosted`):
       - `AF_UNIX` `socketpair` + `sendmsg`/`recvmsg` `SCM_RIGHTS` fd-passing with `MSG_CMSG_CLOEXEC`, checking `fcntl(fd, F_GETFD)` has `FD_CLOEXEC` set on every received fd and verifying zero fd leaks across normal delivery, `MSG_CTRUNC` truncation, and error paths.
       - `socket`, `bind`, `setsockopt_*`, and `getsockopt_*` round-trips on both architectures, including raw kernel error passthrough (`-ENOPROTOOPT` / `-EINVAL` / `-ENOSYS`) for feature probing.
       - `prctl_set_no_new_privs` + `seccomp` BPF filter enforcement in a forked child on `x86_64-linux` (and on `aarch64-linux` only if structured allowlist lowering is used), using the exact `AUDIT_ARCH_*` and `SYS_*` numbers emitted by the target, verifying allowed vs denied syscalls (`-EPERM`/`-ENOSYS`) and exercising a filtered hosted program that allocates, spawns a thread, calls `mir2llvm_sys_mkdir`, and exits cleanly so the documented hosted-runtime syscall set is verified end-to-end.
    3. **Full suite:** update [`mir2llvm/tests/hosted/README.md`](/mir2llvm/tests/hosted/README.md) with the expanded call count, Linux-only scope, and `seccomp` hosted-runtime syscall delta, and run `just ci` on both `x86_64-linux` and `aarch64-linux`.

## Related

- [mir2llvm: hosted Linux runtime support for io_uring, SCM_RIGHTS, and std::process::Command](https://github.com/kixel-ai/rattle2/issues/597) - Part 1 of 3 (`io_uring` Part 2 owns `## Closes`; `std::process::Command` Part 3 is in [#603](https://github.com/kixel-ai/rattle2/pull/603))
- [Run child processes in mir2llvm's hosted runtime](https://github.com/kixel-ai/rattle2/pull/603) - Part 3 of #597 (`std::process::Command`)

## Hosts

- linux
- x86_64 - verifies native x86-64 Linux hosted runtime, `SCM_RIGHTS` `FD_CLOEXEC`, and `seccomp` tests
- aarch64 - verifies aarch64 Linux socket/`SCM_RIGHTS` ABI passthrough and `seccomp` target handling on real ARM64 Linux
