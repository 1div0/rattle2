// The library of `cut`, written by hand for what no proven crate exports yet: a function that cuts a borrow from bytes that Go can
// lend it. `api.json` is its `Api`, as the collector would have it. No value of it is ever made, so nothing may call the rest.
#include "cut.h"

#include <stdlib.h>

uint64_t cut_contract(void) { return CUT_CONTRACT; }

cut_Bytes_ref cut_after(cut_Bytes_ref bytes, size_t count, snek_status *status) {
	if (count > cut_Bytes_ref_len(bytes)) abort();
	*status = 0;
	bytes._snek_opaque[0] += count;
	bytes._snek_opaque[1] -= count;
	return bytes;
}

snek_status cut_Bytes_ref_hold(cut_Bytes_ref self, cut_hold *held) {
	(void)self, (void)held;
	abort();
}

snek_status cut_Bytes_mut_hold(cut_Bytes_mut self, cut_hold *held) {
	(void)self, (void)held;
	abort();
}

const void *cut_hold_ptr(const cut_hold *held) {
	(void)held;
	abort();
}

size_t cut_hold_len(const cut_hold *held) {
	(void)held;
	abort();
}

snek_status cut_hold_release(cut_hold *held) {
	(void)held;
	abort();
}

void cut_Bytes_free(cut_Bytes *self) {
	(void)self;
	abort();
}

cut_Bytes_ref cut_Bytes_as_ref(const cut_Bytes *self, snek_status *status) {
	(void)self, (void)status;
	abort();
}

cut_Bytes_mut cut_Bytes_as_mut(cut_Bytes *self, snek_status *status) {
	(void)self, (void)status;
	abort();
}
