// The library of `cut`, written by hand for what no proven crate exports yet: a function that cuts a borrow from bytes that Go can
// lend it. `api.json` is its `Api`, as the collector would have it. No value of it is ever made, so nothing may call the rest.
#include "cut.h"

#include <stdlib.h>

uint64_t cut_contract(void) { return CUT_CONTRACT; }
void cut_abi_d26bc717f5ced54d(void) {}


snek_status cut_after(cut_Bytes_ref bytes, size_t count, cut_Bytes_ref *out) {
	if (!out) return SNEK_STATUS_NULL_OUT;
	if (count > bytes.len) abort();
	bytes.ptr += count;
	bytes.len -= count;
	*out = bytes;
	return SNEK_STATUS_OK;
}

snek_status cut_hold(const void *node, uint64_t epoch, bool is_mut, cut_hold_room *held) {
	(void)node, (void)epoch, (void)is_mut, (void)held;
	abort();
}

void cut_release(const void *node, uint64_t epoch, bool is_mut, cut_hold_room *held) {
	(void)node, (void)epoch, (void)is_mut, (void)held;
	abort();
}

void cut_Bytes_free(cut_Bytes *self) {
	(void)self;
	abort();
}

snek_status cut_Bytes_as_ref(const cut_Bytes *self, cut_Bytes_ref *out) {
	(void)self, (void)out;
	abort();
}

snek_status cut_Bytes_as_mut(cut_Bytes *self, cut_Bytes_mut *out) {
	(void)self, (void)out;
	abort();
}
