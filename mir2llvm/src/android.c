// LLVM's emulated TLS ABI on 64-bit Android before API 29. All descriptors are private to this library, so their addresses
// identify the locals without assigning process-wide indices. One Bionic key holds all the locals of a thread.
#include <stddef.h>

int pthread_once(int *once, void (*init)(void));
int pthread_key_create(int *key, void (*destroy)(void *));
void *pthread_getspecific(int key);
int pthread_setspecific(int key, const void *value);
void *malloc(size_t size);
void free(void *block);
int posix_memalign(void **block, size_t align, size_t size);
void *memcpy(void *to, const void *from, size_t size);
void *memset(void *block, int byte, size_t size);
_Noreturn void abort(void);

struct descriptor {
  size_t size, align;
  void *index, *initial;
};

struct local {
  const struct descriptor *of;
  void *value;
  struct local *next;
};

static int once, key;

static void destroy(void *head) {
  struct local *it = head;
  if (it && it->of == NULL) {
    while (it) { struct local *next = it->next; free(it->value); free(it); it = next; }
    return;
  }
  // Keep the key populated through Bionic's first destructor round. A host
  // destructor can call back into the library during that round. These locals
  // are non-dropping, so the next round reclaims both old and new locals.
  if (it) { it->of = NULL; pthread_setspecific(key, it); }
}

static void init(void) {
  if (pthread_key_create(&key, destroy) != 0) abort();
}

__attribute__((visibility("hidden"))) void *__emutls_get_address(const struct descriptor *of) {
  if (pthread_once(&once, init) != 0) abort();
  struct local *head = pthread_getspecific(key);
  for (struct local *it = head; it; it = it->next)
    if (it->of == of) return it->value;

  struct local *it = malloc(sizeof *it);
  size_t align = of->align < sizeof(void *) ? sizeof(void *) : of->align;
  if (!it || posix_memalign(&it->value, align, of->size ? of->size : 1) != 0) abort();
  if (of->initial) memcpy(it->value, of->initial, of->size);
  else memset(it->value, 0, of->size);
  it->of = of;
  it->next = head;
  if (pthread_setspecific(key, it) != 0) abort();
  return it->value;
}
