// Linux process support. Link this object beside runtime.c only for hosted translations.
// Rattle's proofs end at MIR. Both the translation and this ABI boundary are tested.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

// Rattle expects the kernel result, including the byte count of sched_getaffinity and negative errno on failure.
// Trailing path lengths describe the memory read by the call. Linux takes the NUL-terminated path alone.
static long result(long value) { return value == -1 ? -errno : value; }

long mir2llvm_sys_clock_gettime(unsigned clock, void *time) {
  return result(syscall(SYS_clock_gettime, clock, time));
}
long mir2llvm_sys_close(unsigned fd) { return result(syscall(SYS_close, fd)); }
long mir2llvm_sys_fdatasync(unsigned fd) { return result(syscall(SYS_fdatasync, fd)); }
long mir2llvm_sys_fsync(unsigned fd) { return result(syscall(SYS_fsync, fd)); }
long mir2llvm_sys_ftruncate(unsigned fd, size_t size) {
  return result(syscall(SYS_ftruncate, fd, size));
}
long mir2llvm_sys_getdents64(unsigned fd, void *buffer, unsigned size) {
  return result(syscall(SYS_getdents64, fd, buffer, size));
}
long mir2llvm_sys_lseek(unsigned fd, size_t offset, unsigned origin) {
  return result(syscall(SYS_lseek, fd, offset, origin));
}
long mir2llvm_sys_mkdir(const char *path, unsigned mode, size_t) {
  return result(syscall(SYS_mkdirat, AT_FDCWD, path, mode));
}
long mir2llvm_sys_nanosleep(const void *time, void *left) {
  return result(syscall(SYS_nanosleep, time, left));
}
long mir2llvm_sys_pread64(unsigned fd, void *buffer, size_t size, size_t offset) {
  return result(syscall(SYS_pread64, fd, buffer, size, offset));
}
long mir2llvm_sys_pwrite64(unsigned fd, const void *buffer, size_t size, size_t offset) {
  return result(syscall(SYS_pwrite64, fd, buffer, size, offset));
}
long mir2llvm_sys_read(unsigned fd, void *buffer, size_t size) {
  return result(syscall(SYS_read, fd, buffer, size));
}
long mir2llvm_sys_readv(unsigned fd, void *buffers, size_t count) {
  return result(syscall(SYS_readv, fd, buffers, count));
}
long mir2llvm_sys_renameat2(unsigned old_dir, const char *old_path, unsigned new_dir, const char *new_path,
                          unsigned flags, size_t, size_t) {
  return result(syscall(SYS_renameat2, old_dir, old_path, new_dir, new_path, flags));
}
long mir2llvm_sys_report(const void *message, size_t size) {
  return result(syscall(SYS_write, STDERR_FILENO, message, size));
}
long mir2llvm_sys_sched_getaffinity(unsigned pid, unsigned size, void *mask) {
  return result(syscall(SYS_sched_getaffinity, pid, size, mask));
}
// statx has the same layout on both targets.
long mir2llvm_sys_statx(unsigned dir, const char *path, unsigned flags, unsigned mask, void *out, size_t) {
  return result(syscall(SYS_statx, dir, path, flags, mask, out));
}
long mir2llvm_sys_unlinkat(unsigned dir, const char *path, unsigned flags, size_t) {
  return result(syscall(SYS_unlinkat, dir, path, flags));
}
long mir2llvm_sys_write(unsigned fd, const void *buffer, size_t size) {
  return result(syscall(SYS_write, fd, buffer, size));
}
long mir2llvm_sys_writev(unsigned fd, const void *buffers, size_t count) {
  return result(syscall(SYS_writev, fd, buffers, count));
}

// The pinned library uses x86-64 flag numbers. Clear all four before inserting any host bits as they overlap.
// O_LARGEFILE has no effect on a 64-bit Linux process and libc may define it as zero.
static unsigned open_flags(unsigned flags) {
  unsigned host = flags & ~(0040000u | 0100000u | 0200000u | 0400000u);
  if (flags & 0040000) host |= O_DIRECT;
  if (flags & 0100000) host |= O_LARGEFILE;
  if (flags & 0200000) host |= O_DIRECTORY;
  if (flags & 0400000) host |= O_NOFOLLOW;
  return host;
}

long mir2llvm_sys_openat(unsigned dir, const char *path, unsigned flags, unsigned mode, size_t) {
  return result(syscall(SYS_openat, dir, path, open_flags(flags), mode));
}

// struct stat as read by Rattle, including padding. Its buffer can have byte alignment.
struct x86_stat {
  uint64_t dev, ino, nlink;
  uint32_t mode, uid, gid, pad;
  uint64_t rdev;
  int64_t size, blksize, blocks;
  int64_t atime, atime_nsec, mtime, mtime_nsec, ctime, ctime_nsec;
  int64_t reserved[3];
};
static_assert(sizeof(struct x86_stat) == 144);

static long pack_stat(void *out, const struct stat *s) {
  struct x86_stat packed = {
      .dev = s->st_dev, .ino = s->st_ino, .nlink = s->st_nlink,
      .mode = s->st_mode, .uid = s->st_uid, .gid = s->st_gid, .rdev = s->st_rdev,
      .size = s->st_size, .blksize = s->st_blksize, .blocks = s->st_blocks,
      .atime = s->st_atim.tv_sec, .atime_nsec = s->st_atim.tv_nsec,
      .mtime = s->st_mtim.tv_sec, .mtime_nsec = s->st_mtim.tv_nsec,
      .ctime = s->st_ctim.tv_sec, .ctime_nsec = s->st_ctim.tv_nsec,
  };
  memcpy(out, &packed, sizeof packed);
  return 0;
}

long mir2llvm_sys_fstat(unsigned fd, void *out) {
  struct stat s;
  return fstat(fd, &s) == -1 ? -errno : pack_stat(out, &s);
}
long mir2llvm_sys_lstat(const char *path, void *out, size_t) {
  struct stat s;
  return lstat(path, &s) == -1 ? -errno : pack_stat(out, &s);
}
long mir2llvm_sys_newfstatat(unsigned dir, const char *path, void *out, unsigned flags, size_t) {
  struct stat s;
  return fstatat(dir, path, &s, flags) == -1 ? -errno : pack_stat(out, &s);
}

void *mir2llvm_map_pages(size_t size) {
  if (!size) return NULL;
  void *memory = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  return memory == MAP_FAILED ? NULL : memory;
}
void mir2llvm_unmap_pages(void *start, size_t size) {
  if (size && munmap(start, size) != 0) abort();
}
void *mir2llvm_remap_pages(void *start, size_t size, size_t new_size) {
  // Rattle only grows a mapping. A null result must leave the old mapping intact.
  if (!size || !new_size || new_size < size) return NULL;
  void *memory = mremap(start, size, new_size, MREMAP_MAYMOVE);
  return memory == MAP_FAILED ? NULL : memory;
}

// C entry points emitted by hosted.rs. A Rattle function pointer uses LLVM fastcc.
extern int mir2llvm_main(void);
extern void mir2llvm_run(void *entry, void *argument);
extern void mir2llvm_destroy_locals(void);

static pthread_key_t exit_key;

static void destroy(void *) {
  // pthreads has already cleared the key. Rattle's joinable threads may have drained the list before notifying join.
  mir2llvm_destroy_locals();
}

struct job {
  void *entry;
  void *argument;
};

static void *run(void *opaque) {
  struct job job = *(struct job *)opaque;
  free(opaque);
  if (pthread_setspecific(exit_key, &exit_key) != 0) abort();
  mir2llvm_run(job.entry, job.argument);
  return NULL;
}

static bool set_stack(pthread_attr_t *attr, size_t bytes) {
  if (!bytes) return true;
  long page = sysconf(_SC_PAGESIZE);
  long minimum = PTHREAD_STACK_MIN;
  if (page <= 0 || minimum <= 0) return false;
  if (bytes < (size_t)minimum) bytes = minimum;
  if (bytes > SIZE_MAX - (page - 1)) return false;
  return pthread_attr_setstacksize(attr, (bytes + page - 1) / page * page) == 0;
}

bool mir2llvm_spawn(void *entry, void *argument, size_t stack_size) {
  pthread_attr_t attr;
  if (pthread_attr_init(&attr) != 0) return false;
  bool started = false;
  if (pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED) == 0 && set_stack(&attr, stack_size)) {
    struct job *job = malloc(sizeof *job);
    if (job) {
      *job = (struct job){entry, argument};
      pthread_t thread;
      started = pthread_create(&thread, &attr, run, job) == 0;
      if (!started) free(job);
    }
  }
  pthread_attr_destroy(&attr);
  return started;
}

// std::env expects two contiguous lists of strings and two contiguous, null-terminated pointer arrays. The loader or
// a constructor may already have changed the environment, so snapshot both lists and the bounds in one read-only mapping.
const void *const *mir2llvm_inputs;

static void inputs(size_t argc, char **argv, char **envp) {
  size_t envc = 0;
  while (envp[envc]) ++envc;
  // Linux bounds the count of arguments and variables by INT_MAX each. Six bounds plus both lists and terminators.
  size_t size = (6 + argc + 1 + envc + 1) * sizeof(void *);
  char **lists[] = {argv, envp};
  for (size_t i = 0; i < 2; ++i) {
    for (char **s = lists[i]; *s; ++s) {
      if (__builtin_add_overflow(size, strlen(*s) + 1, &size)) abort();
    }
  }
  const void **bounds = mir2llvm_map_pages(size);
  if (!bounds) abort();
  const void **next = bounds + 6;
  char *text = (char *)(next + argc + 1 + envc + 1);
  for (size_t i = 0; i < 2; ++i) {
    bounds[i] = text;
    bounds[3 + i] = next;
    for (char **s = lists[i]; *s; ++s) {
      *next++ = text;
      text = stpcpy(text, *s) + 1;
    }
    *next++ = NULL;
  }
  bounds[2] = text;
  bounds[5] = next;
  if (mprotect(bounds, size, PROT_READ) != 0) abort();
  mir2llvm_inputs = bounds;
}

int main(int argc, char **argv, char **envp) {
  inputs(argc, argv, envp);
  if (pthread_key_create(&exit_key, destroy) != 0 || atexit(mir2llvm_destroy_locals) != 0) abort();
  return mir2llvm_main();
}
