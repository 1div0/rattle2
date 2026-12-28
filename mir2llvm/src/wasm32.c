/*
 * What a module of `mir2llvm` for wasm32 is linked with: an allocator, arenas, and what LLVM calls for numbers of 128 bits. It includes
 * nothing. There is one thread, and no system but the memory that grows.
 *
 * Nothing here is proven. `tests/web.rs` runs the allocator against a model of it.
 *
 * Whoever frees a block says how large and how aligned it is, so no block has a header. A size is rounded up to one of its class, and
 * each class has a list of its free blocks. A block never leaves its class, so what one size frees no other one gets.
 */

typedef unsigned char u8;
typedef unsigned int u32;
typedef unsigned long long u64;
typedef __int128 i128;
typedef unsigned __int128 u128;

_Static_assert(sizeof(void *) == 4, "a pointer has 32 bits");

#define EXPORT(name) __attribute__((export_name(name), used))

enum {
	PAGE = 1 << 16,
	/* The most that MIR aligns a number to, and so what each block has at least. */
	LEAST = 16,
	/* Four classes for each power of two from 64 on, so that a class wastes at most a fifth. */
	CLASSES = 4 + 4 * 25,
};

/* The most bytes of a block, as Rattle's `isize` counts them. */
#define MOST 0x7ffffff0u

struct Free {
	struct Free *next;
};

/* All that an arena puts back. */
struct State {
	u8 *next;
	struct Free *lists[CLASSES];
};

extern u8 __heap_base;

static struct State state;
/* Where the memory ends that is the allocator's. */
static u8 *end;
/* The blocks that nobody freed yet, for tests to find a leak. */
static u32 live;
/* What an arena puts back, while there is one. */
static struct State *outer;
static u32 outer_live;

_Noreturn void mir2llvm_abort(void) {
	__builtin_trap();
}

/* The class of a size, and the size that its blocks have. */
static u32 class_of(u32 size, u32 *whole) {
	if (size <= 64) {
		u32 at = size == 0 ? 0 : (size - 1) / LEAST;
		*whole = (at + 1) * LEAST;
		return at;
	}
	/* The power of two that is below it, and which quarter of the way to the next one holds it. */
	u32 power = 31 - (u32)__builtin_clz(size - 1);
	u32 quarter = (size - 1 - (1u << power)) >> (power - 2);
	*whole = (1u << power) + ((quarter + 1) << (power - 2));
	return 4 + 4 * (power - 6) + quarter;
}

/* Has the memory reach this far beyond `state.next`. */
static _Bool reaches(u32 size) {
	u32 has = (u32)(end - state.next);
	if (size <= has) {
		return 1;
	}
	u32 pages = (size - has + PAGE - 1) / PAGE;
	/* A growing memory takes each view of a host's away and may copy all of it, so it grows by an eighth at least. */
	u32 more = (u32)__builtin_wasm_memory_size(0) / 8;
	u32 old = more > pages ? (u32)__builtin_wasm_memory_grow(0, more) : ~0u;
	if (old == ~0u) {
		more = pages;
		old = (u32)__builtin_wasm_memory_grow(0, pages);
	}
	/* Nobody else grows it, so what is new comes right after the end. */
	if (old == ~0u || (u8 *)(old * PAGE) != end) {
		return 0;
	}
	/* All 4 GiB would end at 0. The last page is left out then. */
	u32 last = old + more;
	end = (u8 *)((last > 0xffff ? 0xffff : last) * PAGE);
	return size <= (u32)(end - state.next);
}

static u8 *take(u32 size) {
	if (end == 0) {
		state.next = (u8 *)(((u32)&__heap_base + LEAST - 1) & -(u32)LEAST);
		end = (u8 *)((u32)__builtin_wasm_memory_size(0) * PAGE);
	}
	if (size > MOST) {
		return 0;
	}
	u32 whole;
	struct Free **list = &state.lists[class_of(size, &whole)];
	struct Free *block = *list;
	if (block) {
		*list = block->next;
		return (u8 *)block;
	}
	if (!reaches(whole)) {
		return 0;
	}
	u8 *at = state.next;
	state.next += whole;
	return at;
}

static void give(u8 *block, u32 size) {
	u32 whole;
	u32 class = class_of(size, &whole);
	if (block + whole == state.next) {
		state.next = block;
		return;
	}
	struct Free *free = (struct Free *)block;
	free->next = state.lists[class];
	state.lists[class] = free;
}

/* One that is aligned to more has room for that, and the address of all of it right before its own. */
static u32 with_room(u32 size, u32 align) {
	return align > MOST || size > MOST - align ? MOST + 1 : size + align;
}

EXPORT("allocate") void *mir2llvm_allocate(u32 size, u32 align) {
	u8 *block;
	if (align <= LEAST) {
		block = take(size);
	} else {
		u8 *whole = take(with_room(size, align));
		if (!whole) {
			return 0;
		}
		/* It is at least 16 bytes in, as each block is aligned to so many. */
		block = (u8 *)(((u32)whole + align) & -align);
		((u8 **)block)[-1] = whole;
	}
	live += block != 0;
	return block;
}

void *mir2llvm_allocate_zeroed(u32 size, u32 align) {
	void *block = mir2llvm_allocate(size, align);
	if (block) {
		__builtin_memset(block, 0, size);
	}
	return block;
}

EXPORT("deallocate") void mir2llvm_deallocate(void *block, u32 size, u32 align) {
	live--;
	if (align <= LEAST) {
		give(block, size);
	} else {
		give(((u8 **)block)[-1], with_room(size, align));
	}
}

void *mir2llvm_reallocate(void *block, u32 old, u32 size, u32 align) {
	if (old == 0) {
		return size == 0 ? (void *)align : mir2llvm_allocate(size, align);
	}
	if (size == 0) {
		mir2llvm_deallocate(block, old, align);
		return (void *)align;
	}
	if (align <= LEAST && size <= MOST) {
		u32 before, after;
		if (class_of(old, &before) == class_of(size, &after)) {
			return block;
		}
		/* The last one of all grows and shrinks where it is. */
		if ((u8 *)block + before == state.next && (after <= before || reaches(after - before))) {
			state.next = (u8 *)block + after;
			return block;
		}
	}
	void *other = mir2llvm_allocate(size, align);
	if (other) {
		__builtin_memcpy(other, block, old < size ? old : size);
		mir2llvm_deallocate(block, old, align);
	}
	return other;
}

/*
 * From here to `arena_end`, each new block is past all that there are, and then they all go at once, freed or not. The state from
 * before is in the arena itself. Whoever calls it makes sure that nothing from before leads to a new block, and that nothing from
 * before is freed.
 */
EXPORT("arena_start") _Bool mir2llvm_arena_start(void) {
	if (outer) {
		return 0;
	}
	struct State *before = (struct State *)take(sizeof(struct State));
	if (!before) {
		return 0;
	}
	/* `take` may have changed the state, which has that block no more. */
	*before = state;
	outer = before;
	outer_live = live;
	for (u32 at = 0; at < CLASSES; at++) {
		state.lists[at] = 0;
	}
	return 1;
}

EXPORT("arena_end") void mir2llvm_arena_end(void) {
	if (!outer) {
		__builtin_trap();
	}
	struct State *before = outer;
	state = *before;
	live = outer_live;
	outer = 0;
	give((u8 *)before, sizeof(struct State));
}

EXPORT("live") u32 mir2llvm_live(void) {
	return live;
}

int mir2llvm_compare_bytes(const void *left, const void *right, u32 size) {
	const u8 *a = left, *b = right;
	/* Memory has the least byte first, so the first one that differs is in the lowest bits. */
	for (; size >= 8; size -= 8, a += 8, b += 8) {
		u64 one, other;
		__builtin_memcpy(&one, a, 8);
		__builtin_memcpy(&other, b, 8);
		if (one != other) {
			one = __builtin_bswap64(one);
			other = __builtin_bswap64(other);
			return one < other ? -1 : 1;
		}
	}
	for (; size > 0; size--, a++, b++) {
		if (*a != *b) {
			return *a - *b;
		}
	}
	return 0;
}

int memcmp(const void *left, const void *right, u32 size) {
	return mir2llvm_compare_bytes(left, right, size);
}

int bcmp(const void *left, const void *right, u32 size) {
	return mir2llvm_compare_bytes(left, right, size);
}

/* ---- What LLVM calls for numbers of 128 bits, none of which may use what it is. */

static u128 joined(u64 low, u64 high) {
	return (u128)high << 64 | low;
}

static u64 high_of(u128 it) {
	return (u64)(it >> 64);
}

i128 __multi3(i128 a, i128 b) {
	u64 x = (u64)a, y = (u64)b;
	u64 x0 = (u32)x, x1 = x >> 32, y0 = (u32)y, y1 = y >> 32;
	u64 first = x0 * y0;
	u64 middle = x1 * y0 + (first >> 32);
	u64 other = x0 * y1 + (u32)middle;
	u64 high = x1 * y1 + (middle >> 32) + (other >> 32);
	high += high_of((u128)a) * y + x * high_of((u128)b);
	return (i128)joined(other << 32 | (u32)first, high);
}

i128 __muloti4(i128 a, i128 b, int *overflows) {
	/* Without signs it has at most 2^127, and that only if the result is negative. */
	_Bool is_negative = (a < 0) != (b < 0);
	u128 x = a < 0 ? -(u128)a : (u128)a, y = b < 0 ? -(u128)b : (u128)b;
	u64 xh = high_of(x), yh = high_of(y);
	/* Only one of the two can have a high half, or it is 2^128 at least. */
	u128 across = xh ? (u128)xh * (u64)y : (u128)yh * (u64)x;
	u128 low = (u128)(u64)x * (u64)y;
	u128 whole = low + (across << 64);
	*overflows = (xh && yh) || high_of(across) || whole < low || whole > ((u128)1 << 127) - !is_negative;
	return (i128)((u128)a * (u128)b);
}

i128 __ashlti3(i128 a, int by) {
	u64 low = (u64)a, high = high_of((u128)a);
	if (by & 64) {
		return (i128)joined(0, low << (by & 63));
	}
	if (by == 0) {
		return a;
	}
	return (i128)joined(low << by, high << by | low >> (64 - by));
}

i128 __lshrti3(i128 a, int by) {
	u64 low = (u64)a, high = high_of((u128)a);
	if (by & 64) {
		return (i128)joined(high >> (by & 63), 0);
	}
	if (by == 0) {
		return a;
	}
	return (i128)joined(low >> by | high << (64 - by), high >> by);
}

i128 __ashrti3(i128 a, int by) {
	u64 low = (u64)a, high = high_of((u128)a);
	if (by & 64) {
		return (i128)joined((u64)((long long)high >> (by & 63)), (u64)((long long)high >> 63));
	}
	if (by == 0) {
		return a;
	}
	return (i128)joined(low >> by | high << (64 - by), (u64)((long long)high >> by));
}
