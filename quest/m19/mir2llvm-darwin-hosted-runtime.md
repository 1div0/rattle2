# [M] Add Darwin (macOS) hosted runtime support to mir2llvm

## Goal

Extend [`mir2llvm`](/mir2llvm) and its hosted C runtime so `mir2llvm` translates and executes full hosted Rattle binaries (including `compiler/cli/rattle`, `mirtext`, `interpret`, and `lines`) natively on `aarch64-apple-darwin` (and `x86_64-apple-darwin`) without modifying `library/std`.

Non-goals: building `compiler/cli/rattle` or enabling `snek prove` on macOS (owned by [`/quest/m19/macos-arm64-proving.md`](/quest/m19/macos-arm64-proving.md)), Windows hosted runtime, or verified OS/syscall proofs.

## Plan

Decided 2026-12-26 (maintainer, `/quest-plan`):
- ✅ Run Rattle natively on macOS (`aarch64-apple-darwin`) via a Darwin hosted C shim in `mir2llvm` rather than via a Linux VM (rejected: requiring OrbStack/Colima/Nix Linux builder VM on Macs).

Implementation steps:

- **Darwin 24-syscall ABI shim in [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c) (or a dedicated `mir2llvm/src/hosted_darwin.c` selected on `__APPLE__`):**
  - Translate all 24 Linux syscalls reachable from `compiler/cli/rattle` (the exact set added for Linux in [#492](https://github.com/kixel-ai/rattle2/pull/492)) onto Darwin libc/BSD syscalls, returning `-errno` on error (mapping Darwin `errno` values to Linux x86-64 `errno` numbers where `library/std` inspects them, such as `ENOENT`, `EEXIST`, `EACCES`, `EINVAL`, `EINTR`, `EAGAIN`, `ENOTDIR`, `EISDIR`, `ENOTEMPTY`, `EXDEV`, `ENOSYS`, `ENOMEM`, `ERANGE`, `EPIPE`):
    - `openat`: translate Rattle's hardcoded x86-64 `O_*` flags (`O_CREAT`, `O_EXCL`, `O_TRUNC`, `O_APPEND`, `O_NONBLOCK`, `O_DIRECTORY`, `O_NOFOLLOW`, `O_CLOEXEC`, `O_DIRECT` -> `F_NOCACHE` best-effort) and `AT_FDCWD` (`-100` on Linux -> Darwin `AT_FDCWD`).
    - `fstat`, `lstat`, `newfstatat`: translate Linux `AT_SYMLINK_NOFOLLOW`/`AT_EMPTY_PATH` flags and pack Darwin `struct stat` (`st_atimespec`/`st_mtimespec`/`st_ctimespec`) into Rattle's exact 144-byte x86-64 `struct stat` layout.
    - `statx`: implement via `fstatat` / `fstat` and pack Linux's architecture-independent `struct statx` fields (`stx_mask`, `stx_mode`, `stx_size`, `stx_atime`/`stx_mtime`/`stx_ctime`, `stx_ino`, `stx_nlink`, `stx_dev_*`).
    - `getdents64`: implement via `dup` + `fdopendir` / `readdir` (preserving directory fd offset via `telldir`/`seekdir` or `getdirentries` / `__getdirentries64`) packing Linux `struct linux_dirent64` records (`d_ino`, `d_off`, `d_reclen`, `d_type`, NUL-terminated `d_name`).
    - `renameat2`: map `flags == 0` to `renameat`, `RENAME_NOREPLACE` to `renamex_np(..., RENAME_EXCL)`, `RENAME_EXCHANGE` to `renamex_np(..., RENAME_SWAP)`, and refuse unsupported flags with `-EINVAL`.
    - `sched_getaffinity`: query logical CPU count via `sysctlbyname("hw.logicalcpu", ...)` (fallback `sysconf(_SC_NPROCESSORS_ONLN)`) and set that many bits in the caller's CPU-set buffer, returning the byte count as Linux's syscall does.
    - `clock_gettime` (mapping Linux `CLOCK_REALTIME = 0`, `CLOCK_MONOTONIC = 1`, `CLOCK_MONOTONIC_RAW = 4` to Darwin clock IDs), `nanosleep`, `close`, `fdatasync` (`fcntl(fd, F_FULLFSYNC)` or `fsync`), `fsync`, `ftruncate`, `lseek`, `mkdir`, `pread64`, `pwrite64`, `read`, `readv`, `report`, `unlinkat` (mapping Linux `AT_REMOVEDIR = 0x200` to Darwin `AT_REMOVEDIR`), `write`, `writev`.
  - **Page mapping, threads, TLS drops, and `inputs`:**
    - `mmap`/`munmap` via Darwin `mmap`/`munmap` (`MAP_ANON | MAP_PRIVATE`); implement `mremap` fallback (matching Linux's non-shrinking/reallocation semantics used by Rattle's `heap` or returning `-ENOMEM`/`-EINVAL` cleanly on unsupported flags).
    - `pthread_create` with `pthread_attr_setstacksize` (rounded to page size & `PTHREAD_STACK_MIN`), `pthread_key_create` + `atexit` TLS destructors, and the private read-only `inputs` `Bounds` mapping from `main(argc, argv, envp)`.
- **Enable Darwin targets in [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs) and [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs):**
  - Accept `aarch64-apple-darwin` and `x86_64-apple-darwin` in hosted translation mode (keeping the refusal for library FFI builds and unsupported OSes like Windows).
  - Ensure LLVM symbol prefixes / Mach-O section and TLS conventions (`thread_local` + `mir2llvm_main` entry + `ld64` flags without ELF-only `--no-undefined`) link cleanly on macOS.
- **Verification (proven vs tested):**
  - **Proven:** nothing new (Rattle proves MIR only).
  - **Tested only:** run the hosted integration fixture ([`mir2llvm/tests/hosted/`](/mir2llvm/tests/hosted/)) and C ABI unit tests natively on `mini` (`aarch64-apple-darwin`) in release and ASan/UBSan builds, exercising all 24 syscalls (`std::fs`, `read_dir`/`getdents64`, `metadata` `is_file`/`is_dir`/size/mtime, `renameat2`, `std::env::args`/`vars`, `std::thread::Builder::stack_size` + `thread_local!` drops, `available_parallelism`, `Instant`), plus `just ci` on `mini` and Linux regression check on `azure-arm`.

## Related

- [Enable native `aarch64-darwin` proving on macOS](/quest/m19/macos-arm64-proving.md) - builds native macOS `rattle` and `stdlib` on top of this hosted runtime
- [Use `mir2llvm` as universal non-x86-64 hosted executable backend in `snek`](/quest/m19/snek-llvm-hosted-fallback.md) - runs Rattle tools and binaries on macOS via this runtime

## Hosts

- macos - builds and tests the Darwin hosted C shim and hosted integration fixtures natively on `mini`
- aarch64
