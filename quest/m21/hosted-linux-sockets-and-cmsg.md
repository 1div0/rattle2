# [S] Add Linux sockets, cmsg/SCM_RIGHTS, and prctl_set_no_new_privs to mir2llvm hosted runtime

## Goal

Add the eight Linux socket, ancillary control-message (`cmsg`/`SCM_RIGHTS` + `MSG_CMSG_CLOEXEC`), and `no_new_privs` syscalls already exported by pinned `kixel-ai/rattle` (`02de178b`, with `sendmsg`/`recvmsg` MIR signatures unchanged by merged [`kixel-ai/rattle#25`](https://github.com/kixel-ai/rattle/pull/25)) to [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs) and [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c) — `socket`, `socketpair`, `bind`, `setsockopt_reuseaddr`, `setsockopt_nodelay`, `sendmsg`, `recvmsg`, and `prctl_set_no_new_privs` — using direct Linux `syscall(...)` passthroughs and `Target::MacArm64` translation-time refusal, verified on real `x86_64-linux` and `aarch64-linux` hosts including `AF_UNIX` `socketpair` + `SCM_RIGHTS` `F_GETFD` `FD_CLOEXEC` and zero-fd-leak checks.

Non-goals: `seccomp` and any new `seccomp_get_action_avail` / `setsockopt_*` / `getsockopt_*` syscalls introduced by [`kixel-ai/rattle#53`](https://github.com/kixel-ai/rattle/pull/53) (split into [`/quest/m21/hosted-linux-seccomp-and-sockopts.md`](/quest/m21/hosted-linux-seccomp-and-sockopts.md)), Linux `io_uring` (Part 2 of [#597](https://github.com/kixel-ai/rattle2/issues/597), tracked in [`/quest/m21/hosted-linux-io-uring.md`](/quest/m21/hosted-linux-io-uring.md)), `std::process::Command` child-process spawning (Part 3 of [#597](https://github.com/kixel-ai/rattle2/issues/597), covered by [#603](https://github.com/kixel-ai/rattle2/pull/603)), server/event-loop and Landlock syscalls outside #597 Part 1 (`listen`, `accept4`, `getsockname`, `ioctl_fionbio`, `sendto`, `recvfrom`, `epoll_*`, `timerfd_*`, `eventfd2`, `capset`, `landlock_*`), Darwin/macOS emulation of Linux sockets, or claiming MIR proofs cover `hosted.c` shims or kernel behavior.

## Plan

Decided 2026-12-28 (`/quest-plan`, refining the [#597](https://github.com/kixel-ai/rattle2/issues/597) triage):
- ✅ Split the former `hosted-linux-sockets-scm-rights-seccomp.md` into this immediately unblocked `[S]` quest (covering the 8 syscalls whose exact MIR names and signatures already exist in pinned `02de178b`, including full `msghdr`/`cmsghdr` `SCM_RIGHTS` + `MSG_CMSG_CLOEXEC` passthrough, unchanged by merged `kixel-ai/rattle#25`) and [`/quest/m21/hosted-linux-seccomp-and-sockopts.md`](/quest/m21/hosted-linux-seccomp-and-sockopts.md) (`[S]`, waiting only on draft `kixel-ai/rattle#53`) (rejected: keeping already-pinned socket/`cmsg` shims blocked behind 0-file draft PR #53).
- ✅ Refuse all Linux-only socket, `SCM_RIGHTS`, and `prctl_set_no_new_privs` syscalls at translation time on `Target::MacArm64`, matching `pipe2` in [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L149-L152) (rejected: runtime `-ENOSYS` stubs or partial Darwin emulation).
- ✅ Pass Linux socket, `cmsg`/`SCM_RIGHTS`, and `prctl_set_no_new_privs` arguments directly to `syscall(SYS_..., ...)` without identity constant-translation allowlists, because `SOCK_*`, `SOL_*`, `SO_*`, `MSG_*` (including `MSG_CMSG_CLOEXEC`), `SCM_RIGHTS`, `msghdr`/`cmsghdr`, `sockaddr_*`, and `PR_SET_NO_NEW_PRIVS` share identical values and 64-bit layouts on x86-64 and aarch64 Linux (rejected: maintaining manual allowlists in `hosted.c` that break kernel feature probing).

Current baseline on `main`:
- [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L25-L33) accepts `LinuxX64`, `LinuxArm64`, and `MacArm64`; `CALLS` ([`hosted.rs`](/mir2llvm/src/hosted.rs#L115-L141)) currently defines only 25 file, pipe, clock, and affinity syscalls — zero socket, `cmsg`, or `prctl` syscalls.
- Pinned `kixel-ai/rattle` (`02de178b`) `std::os::linux` and `std::io::messages` already define `socket`, `socketpair`, `bind`, `setsockopt_reuseaddr`, `setsockopt_nodelay`, `sendmsg`, `recvmsg`, and `prctl_set_no_new_privs` (see [`rattle/native_relay/specs/Allows.antt`](/rattle/native_relay/specs/Allows.antt#L13), [`rattle/native_relay/specs/Lib.antt`](/rattle/native_relay/specs/Lib.antt#L21), and [`rattle/lockdown/specs/Claims.antt`](/rattle/lockdown/specs/Claims.antt#L17)).
- [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c) implements direct Linux `result(syscall(SYS_..., ...))` passthroughs (e.g., `mir2llvm_sys_statx`).

Implementation steps:

1. **MIR syscall dispatch & target refusal ([`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs)):**
   - Add `socket`, `socketpair`, `bind`, `setsockopt_reuseaddr`, `setsockopt_nodelay`, `sendmsg`, `recvmsg`, and `prctl_set_no_new_privs` with their exact scalar operand signatures from pinned `02de178b` `std` to `CALLS`.
   - Refuse every one of these Linux-only syscalls at translation time when `self.code.options.target == Target::MacArm64`, naming the syscall (matching `pipe2`).

2. **Linux C syscall shims ([`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c)):**
   - Implement matching `mir2llvm_sys_*` shims in the Linux `#else` block of [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c) as direct `result(syscall(SYS_..., ...))` passthroughs (handling `SYS_setsockopt` for `setsockopt_reuseaddr`/`setsockopt_nodelay` and `SYS_prctl` for `prctl_set_no_new_privs`), adding `_Static_assert` checks for any assumed `msghdr`/`cmsghdr` sizes or offsets.
   - Pass raw kernel `-ENOSYS`, `-ENOPROTOOPT`, `-EINVAL`, and `-EPERM` through unchanged without silent emulation.

3. **Verification (proven vs tested):**
   - **Proven:** 64-bit Rattle MIR syscall contracts in pinned `kixel-ai/rattle` `std` and proved caller crates. MIR proofs remain strictly separate from `mir2llvm` translation and `hosted.c` behavior.
   - **Tested only:**
     - **Translation & refusal ([`mir2llvm/tests/hosted/translate.rs`](/mir2llvm/tests/hosted/translate.rs)):** verify LLVM IR emission for all 8 syscalls on `LinuxX64` and `LinuxArm64`, operand-mismatch rejection, and translation-time refusal on `MacArm64`.
     - **C ABI & kernel behavior ([`mir2llvm/tests/hosted/test.c`](/mir2llvm/tests/hosted/test.c), run via `just llvm hosted` in C17, C23, and C23 + ASan/UBSan on both `x86_64-linux` and `aarch64-linux`):**
       - `AF_UNIX` `socketpair` + `sendmsg`/`recvmsg` `SCM_RIGHTS` fd-passing with `MSG_CMSG_CLOEXEC`, checking `fcntl(fd, F_GETFD)` has `FD_CLOEXEC` set on every received fd and verifying zero fd leaks across normal delivery, `MSG_CTRUNC` truncation, and error paths.
       - `socket`, `bind`, `setsockopt_reuseaddr`, `setsockopt_nodelay`, and `prctl_set_no_new_privs` (in a forked child) round-trips on both architectures, including raw kernel error passthrough (`-ENOPROTOOPT` / `-EINVAL`).
     - Update [`mir2llvm/tests/hosted/README.md`](/mir2llvm/tests/hosted/README.md) with the expanded call count and Linux-only scope, and run `just ci` on both `x86_64-linux` and `aarch64-linux`.

## Related

- [mir2llvm: hosted Linux runtime support for io_uring, SCM_RIGHTS, and std::process::Command](https://github.com/kixel-ai/rattle2/issues/597) - Part 1a of #597 (`hosted-linux-io-uring.md` owns `## Closes`)
- [Add Linux seccomp and fork-added sockopts to mir2llvm hosted runtime](/quest/m21/hosted-linux-seccomp-and-sockopts.md) - Part 1b waiting on `kixel-ai/rattle#53`
- [Add Linux io_uring shims to mir2llvm hosted runtime](/quest/m21/hosted-linux-io-uring.md) - Part 2 building on this socket/`sendmsg`/`recvmsg` foundation
- [Run child processes in mir2llvm's hosted runtime](https://github.com/kixel-ai/rattle2/pull/603) - Part 3 of #597 (`std::process::Command`)

## Hosts

- linux
- x86_64 - verifies x86-64 Linux socket/`SCM_RIGHTS` `FD_CLOEXEC` and `prctl_set_no_new_privs` tests
- aarch64 - verifies aarch64 Linux socket/`SCM_RIGHTS` ABI passthrough on real ARM64 Linux
