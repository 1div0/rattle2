// Misuse and lifetime checks for the opaque C ABI.

#include "boundary.h"
#include "test.h"

#define FAILS(call, why) \
	do { status = 0; (void)(call); CHECK(status == (why)); } while (0)

static boundary_Journal *journal_of(uint8_t byte) {
	boundary_Journal *it = boundary_Journal_new();
	boundary_Journal_push(it, byte, &status);
	CHECK(status == 0);
	return it;
}

static void opaque_borrows(void) {
	boundary_Journal *journal = journal_of(7);
	boundary_Journal_ref journal_ref = boundary_Journal_as_ref(journal, &status);
	boundary_Bytes_ref bytes = boundary_Journal_bytes(journal_ref, &status);
	CHECK(status == 0 && SAME(boundary, boundary_Bytes_ref_hold, bytes, "\7", 1));

	/* A typed hold keeps a runtime borrow alive and is safe to release twice. */
	boundary_hold held = {0};
	CHECK(boundary_Bytes_ref_hold(bytes, &held) == 0);
	FAILS(boundary_Journal_push(journal, 8, &status), SNEK_STATUS_BORROWED);
	CHECK(boundary_hold_ptr(&held) != NULL && boundary_hold_len(&held) == 1);
	CHECK(boundary_hold_release(&held) == 0);
	CHECK(boundary_hold_release(&held) == SNEK_STATUS_OUTLIVED);
	status = 0;
	boundary_Journal_push(journal, 8, &status);
	CHECK(status == 0);

	/* A stale opaque token fails closed after its lender is freed. */
	boundary_Bytes_ref stale = boundary_Journal_bytes(boundary_Journal_as_ref(journal, &status), &status);
	boundary_Journal_free(journal);
	FAILS(boundary_hash(stale, &status), SNEK_STATUS_OUTLIVED);

	/* Mutable holds use a separate typed entry point. */
	status = 0;
	boundary_Bytes *own = boundary_Bytes_zeroed(2);
	boundary_Bytes_mut place = boundary_Bytes_as_mut(own, &status);
	CHECK(status == 0 && boundary_Bytes_mut_len(place) == 2);
	boundary_hold mut = {0};
	CHECK(boundary_Bytes_mut_hold(place, &mut) == 0);
	((uint8_t *)boundary_hold_ptr(&mut))[0] = 9;
	CHECK(boundary_hold_release(&mut) == 0);
	boundary_Bytes_free(own);
}

static void caller_views(void) {
	uint8_t bytes[] = {1, 2, 3};
	boundary_Bytes_ref view = boundary_Bytes_view(bytes, 3);
	CHECK(boundary_Bytes_ref_ptr(view) == bytes && boundary_Bytes_ref_len(view) == 3);
	CHECK(boundary_hash(view, &status) != 0 && status == 0);
	boundary_Bytes_mut mut = boundary_Bytes_view_mut(bytes, 3);
	CHECK(boundary_Bytes_mut_ptr(mut) == bytes && boundary_Bytes_mut_len(mut) == 3);
	status = 0;
	boundary_reverse(mut, &status);
	CHECK(status == 0);
	CHECK(bytes[0] == 3 && bytes[2] == 1);

	/* Empty caller views use aligned non-null sentinels. */
	boundary_Vec_u32_ref empty = boundary_Vec_u32_view(NULL, 0);
	CHECK(boundary_Vec_u32_ref_ptr(empty) != NULL && boundary_Vec_u32_ref_len(empty) == 0);
	boundary_Bytes_mut no_bytes = boundary_Bytes_view_mut(NULL, 0);
	CHECK(boundary_Bytes_mut_ptr(no_bytes) != NULL && boundary_Bytes_mut_len(no_bytes) == 0);
	boundary_String_ref text;
	CHECK(boundary_String_view("ok", 2, &text));
	CHECK(!boundary_String_view("\377", 1, &text));
}

int main(void) {
	at = "runtime";
	RUNTIME(boundary, BOUNDARY_CONTRACT);
	at = "opaque borrows";
	opaque_borrows();
	at = "caller views";
	caller_views();
	return 0;
}
