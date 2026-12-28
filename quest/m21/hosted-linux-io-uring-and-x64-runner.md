# [L] Add Linux io_uring hosted runtime shims and opt-in x86-64 snek hosted runner

## Goal

Implement Linux `io_uring` hosted runtime shims — `io_uring_setup` (including `IORING_SETUP_SINGLE_ISSUER | DEFER_TASKRUN | COOP_TASKRUN | TASKRUN_FLAG | CQSIZE`), `io_uring_enter`, `io_uring_register` (`IORING_REGISTER_PBUF_RING` / `IORING_UNREGISTER_PBUF_RING`), ring `mmap`/`munmap`, and opcodes `IORING_OP_NOP`, `IORING_OP_SENDMSG`, `IORING_OP_RECVMSG`, `IORING_OP_RECVMSG_MULTI`, `IORING_OP_POLL_ADD`, `IORING_OP_TIMEOUT`, `IORING_OP_ASYNC_CANCEL`, and `IORING_OP_FUTEX_WAIT` — in [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs) and [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c), and enable an explicit opt-in **tested-only** `mir2llvm` hosted execution path on `x86_64-linux` in [`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs) (preserving Rattle's verified native x86-64 backend as the default), verified on real `x86_64-linux` and `aarch64-linux` hosts for loopback UDP, cancellation-before-unmap, and CQ reaping.

Non-goals: Linux sockets, `SCM_RIGHTS`, and `seccomp` (Part 1 of [#597](https://github.com/kixel-ai/rattle2/issues/597), already planned in [`/quest/m21/hosted-linux-sockets-scm-rights-seccomp.md`](/quest/m21/hosted-linux-sockets-scm-rights-seccomp.md)), `std::process::Command` child-process spawning (Part 3 of [#597](https://github.com/kixel-ai/rattle2/issues/597), already covered by open draft PR [#603](https://github.com/kixel-ai/rattle2/pull/603)), silently emulating unsupported `io_uring` kernel features on older Linux kernels or Darwin/macOS, silently falling back from verified native x86-64 to `mir2llvm` on `x86_64-linux`, modeling async kernel-shared `io_uring` ring memory in Lean+AnTT `x86-model`/`x86-user`, folding `io_uring` into [`/quest/m16/native-quic-relay.md`](/quest/m16/native-quic-relay.md), or claiming Rattle's MIR ownership proofs cover `mir2llvm` lowering or `hosted.c` C shims.

## Plan

Decided 2026-12-28 (maintainer triage of [#597](https://github.com/kixel-ai/rattle2/issues/597)):
- ✅ Split `io_uring` + the opt-in `snek` `x86_64-linux` hosted runner into its own `[L]` quest after [`/quest/m21/hosted-linux-sockets-scm-rights-seccomp.md`](/quest/m21/hosted-linux-sockets-scm-rights-seccomp.md) (Part 1 is already planned in `quest/m21/`, Part 3 `std::process::Command` is already covered by open draft PR [#603](https://github.com/kixel-ai/rattle2/pull/603) `mir2llvm-child-processes`, and this quest owns `## Closes #597`) (rejected: bundling sockets/`SCM_RIGHTS`, `io_uring`, and `std::process::Command` into one `[XL]` quest; folding `io_uring` into [`/quest/m16/native-quic-relay.md`](/quest/m16/native-quic-relay.md), which is an `x86_64` verified-native `epoll`+`native_ffi` benchmark).
- ✅ Keep verified native x86-64 as `snek`'s default and expose `mir2llvm` hosted execution on `x86_64-linux` strictly as an explicit opt-in tested-only path (rejected: silently falling back to `mir2llvm` on `x86_64-linux` when Rattle's native linker refuses an unmodeled syscall).
- ✅ Refuse `io_uring` syscalls at translation time on `Target::MacArm64` (matching `pipe2` at [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L97-L99) and Part 1's Linux-only syscalls) and surface raw Linux kernel errors (`-ENOSYS`, `-EINVAL`, `-EOPNOTSUPP`) on older Linux kernels without silent emulation (rejected: runtime `-ENOSYS` stubs on macOS; userspace fallback emulation for missing `io_uring` opcodes or flags).

Verified baseline on `main`:
- [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L20-L29) (`check`) already accepts `Target::LinuxX64`, `Target::LinuxArm64`, and `Target::MacArm64`.
- [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L61-L115) defines `CALLS` and `hosted_system_call` with `Target::MacArm64` translation-time refusal (`pipe2` at lines 97–99); [`/quest/m21/hosted-linux-sockets-scm-rights-seccomp.md`](/quest/m21/hosted-linux-sockets-scm-rights-seccomp.md) sets the exact direct Linux `syscall(...)` passthrough and target-refusal conventions for Part 1's socket/`cmsg` syscalls.
- [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c#L409-L504) implements Linux syscall shims via direct `result(syscall(SYS_..., ...))` passthroughs (e.g. `mir2llvm_sys_statx` at lines 468–472). Lines 550–584 only provide anonymous `mir2llvm_map_pages`, `mir2llvm_unmap_pages`, and `mir2llvm_remap_pages` — there are no fd-backed shared-ring `mmap`/`munmap` syscall shims yet.
- [`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L166-L179) explicitly rejects `Target::LinuxX64` in `host_target()` (`matches!(target, Target::LinuxArm64 | Target::MacArm64)`) and wires `use_hosted()` to `!crate::is_native()`.
- [`snek/src/main.rs`](/snek/src/main.rs#L492-L498), [`snek/src/main.rs`](/snek/src/main.rs#L547-L555), and [`snek/src/main.rs`](/snek/src/main.rs#L1457-L1460) instantiate `hosted: Option<hosted_llvm::Builder>` only when `hosted_llvm::use_hosted()` is true (`!is_native()`), [`snek/src/repo.rs`](/snek/src/repo.rs#L976) populates `hosted_tooling` only when `!crate::is_native()`, [`snek/src/main.rs`](/snek/src/main.rs#L597) and [`snek/src/main.rs`](/snek/src/main.rs#L704) switch `[foreign]` proving and `snek status` targets host-wide on `uses_hosted()`, while [`snek/src/plan.rs`](/snek/src/plan.rs#L33) (`HOSTED_BUILD`), [`snek/src/plan.rs`](/snek/src/plan.rs#L683) (`Plan::for_hosted`), and [`snek/src/drive.rs`](/snek/src/drive.rs#L248-L315) (`"tested (mir2llvm)\n"`, `check_proven`) already keep native Linux and hosted-LLVM builds distinct.
- [`mir2llvm/tests/hosted/check.rs`](/mir2llvm/tests/hosted/check.rs#L7-L39) compiles and runs [`mir2llvm/tests/hosted/test.c`](/mir2llvm/tests/hosted/test.c) via `just llvm hosted` in `-std=c17`, `-std=c23`, and `-std=c23 -fsanitize=address,undefined -fno-sanitize-recover=all`.

Implementation steps once `Waiting` and `Required` clear:

1. **MIR syscall dispatch & target refusal ([`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs)):**
   - Add the exact MIR syscall names and scalar signatures exported by the pinned `kixel-ai/rattle` `std::os::linux::io_uring` implementation (`io_uring_setup`, `io_uring_enter`, `io_uring_register`, plus the exact ring `mmap`/`munmap` syscall(s) decided by `kixel-ai/rattle`'s `quest/m2/linux-io-uring.md` shared-ring design gate) to `CALLS`, matching Part 1's conventions.
   - Refuse every `io_uring` and Linux-only ring-mapping syscall at translation time on `Target::MacArm64`, naming the syscall (matching `pipe2` at [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs#L97-L99)).

2. **Linux C syscall shims & raw kernel error passthrough ([`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c)):**
   - Implement direct `result(syscall(SYS_io_uring_setup, ...))`, `result(syscall(SYS_io_uring_enter, ...))`, `result(syscall(SYS_io_uring_register, ...))`, and fd-backed ring `mmap`/`munmap` shims in the Linux `#else` block of [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c#L409-L504) (passing exact kernel return values and negative errno through untouched). Keep `hosted.c` strictly passthrough-only without hiding teardown logic inside `munmap`/`close` — the proven `std::os::linux::io_uring` library and `test.c` own the cancel (`IORING_OP_ASYNC_CANCEL`) → CQ reap → `munmap` → `close` sequence.
   - Pass raw kernel `-ENOSYS`, `-EINVAL`, `-EOPNOTSUPP`, and `-EPERM` (e.g. `kernel.io_uring_disabled` or seccomp-restricted containers) through cleanly for runtime feature probing — **never** silently emulate unsupported kernel features (`IORING_OP_FUTEX_WAIT` requires Linux ≥6.7, `IORING_SETUP_DEFER_TASKRUN` ≥6.1, `IORING_OP_RECVMSG_MULTI` ≥6.0, `IORING_REGISTER_PBUF_RING` / `IORING_UNREGISTER_PBUF_RING` ≥5.19).
   - Audit every `io_uring` setup/enter/register/`mmap` flag constant across x86-64 and aarch64 Linux headers (translating only bits that genuinely differ; never adding identity allowlists that break probing). Keep `<linux/io_uring.h>` `_Static_assert` checks (`io_uring_params`, `io_sqring_offsets`, `io_cqring_offsets`, `io_uring_sqe`, `io_uring_cqe`, `io_uring_buf_reg`, `io_uring_buf_ring`) in [`mir2llvm/tests/hosted/test.c`](/mir2llvm/tests/hosted/test.c) rather than `hosted.c` so unrelated hosted programs still compile on hosts with older (<5.19) kernel headers.

3. **Explicit opt-in tested-only `snek` hosted-LLVM runner on `x86_64-linux` ([`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs), [`snek/src/main.rs`](/snek/src/main.rs), [`snek/src/plan.rs`](/snek/src/plan.rs), [`snek/src/repo.rs`](/snek/src/repo.rs), [`snek/src/drive.rs`](/snek/src/drive.rs)):**
   - Extend `host_target()` in [`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L166-L174) to permit `Target::LinuxX64` when explicitly opted in, while keeping `use_hosted()` returning `false` by default on `x86_64-linux` so verified native x86-64 stays the default for all programs that do not opt in.
   - Add an explicit opt-in hosted-LLVM mode in `snek` scoped to executable building/running (an explicit `--hosted` CLI flag on executable-building commands, or a per-crate `snek.toml` opt-in for binaries targeting unmodeled syscalls like `io_uring`) rather than flipping host-wide `use_hosted()`:
     - Never silently fall back to `mir2llvm` when Rattle's native x86-64 linker refuses an unmodeled syscall.
     - On `x86_64-linux`, wire [`snek/src/repo.rs`](/snek/src/repo.rs#L976) / `join_tool` ([`snek/src/plan.rs`](/snek/src/plan.rs#L1918-L1935)) so opted-in hosted builds reuse the native x86-64 `join`/`mirtext` tools instead of requiring ARM64-bundle `helpers.sha256` entries.
     - Preserve native `[foreign]` verdict + axiom checking on `x86_64-linux` ([`snek/src/main.rs`](/snek/src/main.rs#L597)) — the opt-in affects executable lowering, never bypassing x86-64 axiom checks — and keep `snek status` on `x86_64-linux` ([`snek/src/main.rs`](/snek/src/main.rs#L704)) able to show both native `Target::Linux` and opted-in `Target::Hosted` records.
     - Keep `hosted_llvm::check_proven` enforced on proven hosted builds, record opted-in builds under `Target::Hosted` (distinct from verified native `Target::Linux`), and explicitly label output as **tested only (`mir2llvm`)** so Rattle's MIR ownership proofs remain strictly separate from tested LLVM lowering and `hosted.c` C shims.
   - Update unit tests in [`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L436-L442) (`hosted_selection_keeps_x86_native_default`) and add tests verifying explicit `LinuxX64` opt-in, default native preservation, `[foreign]` axiom-check preservation, and `Target::Hosted` standing visibility.

4. **Verification on real dual-arch Linux hosts (`x86_64-linux` + `aarch64-linux`):**
   - **Proven:** 64-bit Rattle MIR buffer/ring ownership, opcode/argument guards, and teardown contracts in the pinned `kixel-ai/rattle` `std::os::linux::io_uring` and proved caller crates. Keep MIR ownership proofs strictly distinct from `mir2llvm` translation and `hosted.c` behavior.
   - **Tested only:**
     1. **Translation & refusal ([`mir2llvm/tests/hosted/translate.rs`](/mir2llvm/tests/hosted/translate.rs)):** verify LLVM IR emission for every `io_uring` and ring-mapping syscall on `LinuxX64` and `LinuxArm64`, operand-mismatch rejection, and translation-time refusal on `MacArm64`.
     2. **C ABI, layout, and kernel lifecycle ([`mir2llvm/tests/hosted/test.c`](/mir2llvm/tests/hosted/test.c), run via `just llvm hosted` in C17, C23, and C23 + ASan/UBSan where compatible with kernel-shared ring `mmap`):**
        - `_Static_assert` layout verification against `<linux/io_uring.h>` for `io_uring_params`, `io_sqring_offsets`, `io_cqring_offsets`, `io_uring_sqe`, `io_uring_cqe`, `io_uring_buf_reg`, and `io_uring_buf_ring` on both `x86_64-linux` and `aarch64-linux`.
        - Kernel-capability-gated exercises of `io_uring_setup` (`IORING_SETUP_SINGLE_ISSUER | DEFER_TASKRUN | COOP_TASKRUN | TASKRUN_FLAG | CQSIZE`), `NOP`, `TIMEOUT`, `POLL_ADD`, loopback UDP `SENDMSG`/`RECVMSG`/`RECVMSG_MULTI` + `PBUF_RING` replenishment, `FUTEX_WAIT` (run live on Linux ≥6.7; verify raw `-ENOSYS`/`-EINVAL` probe passthrough on older kernels), `ASYNC_CANCEL` + full CQ reaping of in-flight and multishot SQEs before ring `munmap` and fd close, and concurrent failure cleanup (partial setup/registration failures and cancellation under traffic with zero fd or mapping leaks), handling `-EPERM` (`kernel.io_uring_disabled` / seccomp) as an explicit visible skip rather than silent emulation.
        - Report which kernel features actually executed live and keep live kernel-dependent `io_uring` runs in an uncached gate (`cache = false` in `quest.toml`) so a cached pass from an older or restricted kernel cannot mask skipped checks on a 6.7+ host.
     3. **End-to-end hosted Rattle binary & `snek` runner checks:**
        - Build and run an end-to-end hosted Rattle `io_uring` loopback UDP fixture (either outside `snek prove --check` like [`mir2llvm/tests/hosted/`](/mir2llvm/tests/hosted/) or wired through the per-crate opt-in so `Plan::verdicts` at [`snek/src/plan.rs`](/snek/src/plan.rs#L1617) does not try to native-link it during `just ci`) on both real `x86_64-linux` (exercising the explicit opt-in hosted-LLVM path and confirming default native x86-64 refuses `io_uring` without silent fallback, per `kixel-ai/rattle`'s `quest/m2/linux-io-uring.md`) and `aarch64-linux`.
        - Update [`mir2llvm/tests/hosted/README.md`](/mir2llvm/tests/hosted/README.md) with the `io_uring` calls, kernel version requirements, and explicit opt-in `x86_64-linux` tested-only boundary.
        - Run `just ci` on both `x86_64-linux` and `aarch64-linux`.

## Waiting

- kixel-ai/rattle: `quest/m2/linux-io-uring.md` landed and pinned in [`snek.toml`](/snek.toml) - check `kixel-ai/rattle` `main` for the merged `quest/m2/linux-io-uring.md` PR (with its upfront MIR shared-ring design gate resolved, which makes the exact MIR syscall names and scalar signatures provisional until it lands) and verify `[rattle].commit` and the rebuilt per-arch `stdlib` hashes in [`snek.toml`](/snek.toml) pin a commit containing it.

## Required

- [Add Linux sockets, SCM_RIGHTS, and seccomp to mir2llvm hosted runtime](/quest/m21/hosted-linux-sockets-scm-rights-seccomp.md) - provides the Linux socket and `sendmsg`/`recvmsg`/`cmsg` hosted syscall foundation (Part 1 of #597)

## Closes

- https://github.com/kixel-ai/rattle2/issues/597

## Related

- [Run child processes in mir2llvm's hosted runtime](https://github.com/kixel-ai/rattle2/pull/603) - Part 3 of #597 (`std::process::Command`)
- [`kixel-ai/rattle#10`](https://github.com/kixel-ai/rattle/issues/10) - upstream `io_uring` MIR modeling and `std::os::linux::io_uring` wrappers (`quest/m2/linux-io-uring.md`)
- [Build an experimental native x86-64 Rattle QUIC relay](/quest/m16/native-quic-relay.md) - separate `x86_64` verified-native benchmark over `native_ffi`, kept distinct from `mir2llvm` hosted `io_uring`

## Hosts

- linux
- x86_64 - verifies x86-64 `io_uring` ABI/lifecycle, explicit opt-in `snek` hosted-LLVM runner, and default native x86-64 preservation
- aarch64 - verifies aarch64 `io_uring` ABI/struct layouts, loopback UDP, cancellation-before-unmap, and CQ reaping on real ARM64 Linux
