// Stand in for the three wrappers emitted by hosted.rs. In particular this worker, unlike std::thread's, leaves
// its destructors entirely to the pthread key.
#include "hosted.c"
#include <assert.h>
#include <semaphore.h>
#include <stdio.h>

static sem_t done;
static _Thread_local bool worker;
static const size_t requested = 12 * 1024 * 1024 + 1;

void mir2llvm_run(void *entry, void *argument) {
  assert(entry == &done && argument == &done);
  worker = true;
  pthread_attr_t attr;
  assert(!pthread_getattr_np(pthread_self(), &attr));
  size_t stack;
  assert(!pthread_attr_getstacksize(&attr, &stack));
  assert(stack >= requested && stack % sysconf(_SC_PAGESIZE) == 0);
  assert(!pthread_attr_destroy(&attr));
}

void mir2llvm_destroy_locals(void) {
  if (worker) {
    puts("worker exit");
    assert(!sem_post(&done));
  } else {
    puts("main exit");
  }
}

static void flags(void) {
  assert(open_flags(0040000) == O_DIRECT);
  assert(open_flags(0100000) == O_LARGEFILE);
  assert(open_flags(0200000 | O_CLOEXEC) == (O_DIRECTORY | O_CLOEXEC));
  assert(open_flags(0400000) == O_NOFOLLOW);
  assert(!symlink("file", "link"));
  assert(mir2llvm_sys_openat(AT_FDCWD, "link", 0400000, 0, 5) == -ELOOP);
  assert(mir2llvm_sys_openat(AT_FDCWD, "file", 0200000, 0, 5) == -ENOTDIR);
}

static uint64_t word(const unsigned char *p) {
  uint64_t value;
  memcpy(&value, p, sizeof value);
  return value;
}

static void metadata(void) {
  int fd = open("file", O_CREAT | O_RDWR, 0600);
  assert(fd >= 0);
  assert(!ftruncate(fd, 567));
  assert(!link("file", "alias"));
  flags();
  struct stat own;
  assert(!fstat(fd, &own));
  unsigned char bytes[146] = {0};
  unsigned char *out = bytes + 1;
  assert(mir2llvm_sys_fstat(fd, out) == 0);
  assert(word(out) == own.st_dev && word(out + 8) == own.st_ino);
  assert(word(out + 16) == 2 && (uint32_t)word(out + 24) == own.st_mode);
  assert(word(out + 48) == 567 && word(out + 56) == (uint64_t)own.st_blksize);
  assert(word(out + 88) == (uint64_t)own.st_mtim.tv_sec && word(out + 96) == (uint64_t)own.st_mtim.tv_nsec);
  assert(word(out + 136) == 0 && bytes[0] == 0 && bytes[145] == 0);
  assert(!close(fd));
  unsigned char other[144];
  assert(!mir2llvm_sys_newfstatat(AT_FDCWD, "link", other, 0, 5));
  assert(!memcmp(out, other, sizeof other));
  assert(!mir2llvm_sys_lstat("link", other, 5));
  assert(S_ISLNK(word(other + 24)));
  assert(mir2llvm_sys_fstat(-1, out) == -EBADF);
}

int mir2llvm_main(void) {
  const void *const *b = mir2llvm_inputs;
  const char *const *argv = b[3];
  assert(!strcmp(argv[1], "two words"));
  assert(!argv[2] && !argv[3]);
  assert(b[0] == argv[0] && b[1] == argv[1] + strlen(argv[1]) + 1 && b[2] == b[1]);
  assert(b[4] == argv + 3 && b[5] == argv + 4);
  metadata();
  unsigned char mask[1024];
  assert(mir2llvm_sys_sched_getaffinity(0, sizeof mask, mask) > 0);
  size_t page = sysconf(_SC_PAGESIZE);
  unsigned char *p = mir2llvm_map_pages(page);
  assert(p && !p[0]);
  p[0] = 123;
  assert(!mir2llvm_remap_pages(p, page, page - 1) && p[0] == 123);
  assert(!mir2llvm_remap_pages(p, page, 0) && p[0] == 123);
  p = mir2llvm_remap_pages(p, page, page * 2);
  assert(p && p[0] == 123);
  p[page] = 5;
  mir2llvm_unmap_pages(p, page * 2);
  assert(!sem_init(&done, 0, 0));
  assert(!mir2llvm_spawn(&done, NULL, SIZE_MAX));
  assert(mir2llvm_spawn(&done, &done, requested));
  assert(!sem_wait(&done));
  assert(!sem_destroy(&done));
  return 0;
}
