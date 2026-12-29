#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "courier.h"

static void show(courier_Bytes_ref view) {
	for (size_t i = 0; i < view.len; i++) printf("%02x", view.ptr[i]);
	puts("");
}

int main(void) {
	assert(courier_contract() == COURIER_CONTRACT);
	const uint8_t request[] = {0, 255, 17};
	courier_Bytes_ref bytes = courier_Bytes_view(request, sizeof request);
	courier_Queue *q = courier_Queue_new();
	snek_status s = 0;
	assert(courier_Queue_send(q, bytes, &s) && !s);
	courier_Bytes_ref view = courier_Queue_view(courier_Queue_as_ref(q), &s);
	assert(!s);
	show(view);
	courier_Bytes *owned = courier_Queue_take(q, &s);
	assert(!s);
	show(courier_Bytes_as_ref(owned, &s));
	assert(!s);
	show(courier_Queue_view(courier_Queue_as_ref(q), &s));
	assert(!s);
	courier_Bytes_free(owned);

	/* Free must defer destruction until the last hold ends. */
	assert(courier_Queue_send(q, bytes, &s) && !s);
	view = courier_Queue_view(courier_Queue_as_ref(q), &s);
	courier_hold_room held;
	courier_hold(view.node, view.epoch, false, &s, &held);
	assert(!s);
	owned = courier_Queue_take(q, &s);
	assert(s == SNEK_STATUS_BORROWED);
	courier_Queue_free(q);
	assert(view.len == sizeof request && !memcmp(request, view.ptr, view.len));
	courier_release(view.node, view.epoch, false, &held);
	s = 0;
	courier_Bytes_eq(view, bytes, &s);
	assert(s == SNEK_STATUS_OUTLIVED);
}
