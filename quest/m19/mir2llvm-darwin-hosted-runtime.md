# [M] Add Darwin (macOS) hosted runtime support to mir2llvm

## Goal

Extend [`mir2llvm`](/mir2llvm) and its hosted C runtime so `mir2llvm` translates and executes full hosted Rattle binaries (including `compiler/cli/rattle`, `mirtext`, `interpret`, and `lines`) natively on `aarch64-apple-darwin` without modifying `library/std`.

Non-goals: `x86_64-apple-darwin` hosted support (refuse loudly until needed — only `aarch64-apple-darwin` is tested on `mini`), building `compiler/cli/rattle` or enabling `snek prove` on macOS (owned by [`/quest/m19/macos-arm64-proving.md`](/quest/m19/macos-arm64-proving.md)), Windows hosted runtime, or verified OS/syscall proofs.

## Plan

Decided 2026-12-26 (maintainer, `/quest-plan`):
- ✅ Run Rattle natively on macOS (`aarch64-apple-darwin`) via a Darwin hosted C shim in `mir2llvm` rather than via a Linux VM (rejected: requiring OrbStack/Colima/Nix Linux builder VM on Macs).
- ✅ Scope Darwin hosted runtime support strictly to `aarch64-apple-darwin` (refusing `x86_64-apple-darwin` loudly rather than carrying an untested target).

Implementation steps:

- **Darwin 24-syscall ABI shim in [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c) (or a dedicated `mir2llvm/src/hosted_darwin.c` selected on `__APPLE__`):**
  - Translate all 24 Linux syscalls reachable from `compiler/cli/rattle` (the exact set added for Linux in [#492](https://github.com/kixel-ai/rattle2/pull/492)) onto Darwin libc/BSD syscalls, returning negative Linux x86-64 `errno` numbers on error (translating Darwin `errno` values where they differ from Linux x86-64, including `EAGAIN`, `EDEADLK`, `ENAMETOOLONG`, `ENOTEMPTY`, `ELOOP`, `ENOMSG`, `ENOSYS`, `EOVERFLOW`, `ENOTSUP`/`EOPNOTSUPP`):
    - `openat`: translate Rattle's hardcoded x86-64 `O_*` flags (`O_CREAT`, `O_EXCL`, `O_TRUNC`, `O_APPEND`, `O_NONBLOCK`, `O_DIRECTORY`, `O_NOFOLLOW`, `O_CLOEXEC`, `O_DIRECT` -> `fcntl(fd, F_NOCACHE, 1)` best-effort) and Linux `AT_FDCWD` (`-100`) -> Darwin `AT_FDCWD`.
    - `fstat`, `lstat`, `newfstatat`: translate Linux `AT_SYMLINK_NOFOLLOW`/`AT_EMPTY_PATH` flags and pack Darwin `struct stat` (`st_atimespec`/`st_mtimespec`/`st_ctimespec`) into Rattle's exact 144-byte x86-64 `struct stat` layout.
    - `statx`: implement via `fstatat` / `fstat` and pack Linux's architecture-independent `struct statx` fields (`stx_mask`, `stx_mode`, `stx_size`, `stx_atime`/`stx_mtime`/`stx_ctime`, `stx_ino`, `stx_nlink`, `stx_dev_*`).
    - `getdents64`: implement via `__getdirentries64` (or a mutex-guarded per-fd `DIR*` table entry created on first call and closed/removed on `mir2llvm_sys_close`, never reopening `fdopendir` per call) packing Linux `struct linux_dirent64` records (`d_ino`, `d_off`, `d_reclen`, `d_type`, NUL-terminated `d_name`) so multi-buffer directory reads preserve exact cursor state without skipping or repeating entries.
    - `renameat2`: map `flags == 0` to `renameat`, `RENAME_NOREPLACE` to `renameatx_np(..., RENAME_EXCL)`, `RENAME_EXCHANGE` to `renameatx_np(..., RENAME_SWAP)`, and refuse unsupported flags with `-EINVAL`.
    - `sched_getaffinity`: query logical CPU count via `sysctlbyname("hw.logicalcpu", ...)` (fallback `sysconf(_SC_NPROCESSORS_ONLN)`) and set that many bits in the caller's CPU-set buffer, returning the byte count as Linux's syscall does.
    - `clock_gettime` (mapping Linux `CLOCK_REALTIME = 0`, `CLOCK_MONOTONIC = 1`, `CLOCK_MONOTONIC_RAW = 4` to Darwin clock IDs), `nanosleep`, `close`, `fdatasync` (`fcntl(fd, F_FULLFSYNC)` or `fsync`), `fsync`, `ftruncate`, `lseek`, `mkdir`, `pread64`, `pwrite64`, `read`, `readv`, `report`, `unlinkat` (mapping Linux `AT_REMOVEDIR = 0x200` to Darwin `AT_REMOVEDIR`), `write`, `writev`.
  - **Page mapping, threads, TLS drops, and `inputs`:**
    - `mir2llvm_map_pages` / `mir2llvm_unmap_pages` via Darwin `mmap`/`munmap` (`MAP_ANON | MAP_PRIVATE`), matching Linux's abort-on-`munmap`-failure behavior.
    - `mir2llvm_remap_pages`: returns a pointer (never `-errno`), matching [`mir2llvm/src/hosted.c`](/mir2llvm/src/hosted.c#L128-L134) — on shrink return the original pointer cleanly, on grow `mmap` a new region, `memcpy` the old contents, `munmap` the old region, and return the new pointer; on any allocation or flag failure return `NULL` with the old mapping left intact.
    - `pthread_create` with `pthread_attr_setstacksize` (rounded to page size & `PTHREAD_STACK_MIN`), `pthread_key_create` + `atexit` TLS destructors, and the private read-only `inputs` `Bounds` mapping from `main(argc, argv, envp)`.
- **Enable `aarch64-apple-darwin` in [`mir2llvm/src/hosted.rs`](/mir2llvm/src/hosted.rs) and [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs):**
  - Accept `aarch64-apple-darwin` in hosted translation mode (refusing `x86_64-apple-darwin`, Windows, and library FFI hosted-only intrinsics loudly).
  - Ensure LLVM symbol prefixes / Mach-O section and TLS conventions (`thread_local` + `mir2llvm_main` entry + Apple `ld` link flags without ELF-only `--no-undefined`) link cleanly on macOS.
- **Verification (proven vs tested):**
  - **Proven:** nothing new (Rattle proves MIR only).
  - **Tested only:** run the hosted integration fixture ([`mir2llvm/tests/hosted/`](/mir2llvm/tests/hosted/)) and C ABI unit tests natively on `mini` (`aarch64-apple-darwin`) in release and ASan/UBSan builds, exercising all 24 syscalls (including multi-buffer `read_dir`/`getdents64` over >100 entries, `renameat2` with non-cwd `dirfd`, `mir2llvm_remap_pages` grow/shrink/failure returning `NULL`, `metadata` `is_file`/`is_dir`/size/mtime, `std::env::args`/`vars`, `std::thread::Builder::stack_size` + `thread_local!` drops, `available_parallelism`, `Instant`), plus `just ci` on `mini` and Linux regression check on `azure-arm`.

## Related

- [Enable native `aarch64-darwin` proving on macOS via `mir2llvm`](/quest/m19/macos-arm64-proving.md) - builds native macOS `rattle` and `stdlib` on top of this hosted runtime
- [Use `mir2llvm` as universal non-x86-64 hosted executable backend in `snek`](/quest/m19/snek-llvm-hosted-fallback.md) - runs Rattle tools and binaries on macOS via this runtime

## Hosts

- macos - builds and tests the Darwin hosted C shim and hosted integration fixtures natively on `mini`
- aarch64
