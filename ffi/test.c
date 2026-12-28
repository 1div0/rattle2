// Writes each kind of message through the C header, reads it back, and passes a frame through the cache. Then a value of one crate
// goes into a function of another, where it is.

#include "snek_moq.h"
#include "test.h"

static const snek_moq_wire_Version version = SNEK_MOQ_WIRE_VERSION_LITE07;

static snek_moq_Bytes_ref view(const char *text) {
	return snek_moq_Bytes_view((const uint8_t *)text, strlen(text));
}

static void comes_back(snek_moq_wire_Kind kind, snek_moq_wire_Message *message) {
	snek_moq_wire_Message *same = snek_moq_wire_Message_clone(snek_moq_wire_Message_as_ref(message), &status);
	snek_moq_Bytes *bytes;
	snek_moq_wire_EncodeError write_error;
	CHECK(snek_moq_wire_write(version, message, &bytes, &write_error, &status) && status == 0);
	snek_moq_wire_Message_free(message);
	snek_moq_Bytes_ref lent = snek_moq_Bytes_as_ref(bytes, &status);
	snek_moq_wire_Read *read;
	snek_moq_wire_ReadError read_error;
	CHECK(snek_moq_wire_read(version, kind, lent, &read, &read_error, &status) && status == 0);
	size_t consumed;
	snek_moq_wire_Read_into_fields(read, &message, &consumed, &status);
	CHECK(status == 0 && consumed == lent.len);
	CHECK(snek_moq_wire_Message_eq(snek_moq_wire_Message_as_ref(message), snek_moq_wire_Message_as_ref(same), &status));
	CHECK(status == 0);
	snek_moq_wire_Message_free(same);
	snek_moq_wire_Read_free(read);
	snek_moq_wire_Message_free(message);
	snek_moq_Bytes_free(bytes);
}

// A datagram of these bytes, which move into it.
static snek_moq_wire_Message *datagram(snek_moq_Bytes *payload) {
	snek_moq_wire_Datagram *it =
		snek_moq_wire_Datagram_from_fields(3, (snek_moq_option_u64){.some = false}, 4, payload, &status);
	snek_moq_wire_Message *message = snek_moq_wire_Message_new_datagram(it, &status);
	CHECK(status == 0);
	snek_moq_wire_Datagram_free(it);
	snek_moq_Bytes_free(payload);
	return message;
}

static void messages(void) {
	at = "messages";
	comes_back(SNEK_MOQ_WIRE_KIND_GROUP, snek_moq_wire_Message_new_group((snek_moq_wire_Group){1, UINT64_MAX, 2}));
	comes_back(SNEK_MOQ_WIRE_KIND_PROBE,
		snek_moq_wire_Message_new_probe((snek_moq_wire_Probe){{true, 5}, {.some = false}}));
	comes_back(SNEK_MOQ_WIRE_KIND_DATAGRAM, datagram(snek_moq_Bytes_clone(view("payload"), &status)));

	snek_moq_String_ref text;
	CHECK(snek_moq_String_view("expired", 7, &text));
	snek_moq_String *reason = snek_moq_String_clone(text, &status);
	snek_moq_wire_AuthError *refusal = snek_moq_wire_AuthError_from_fields(6, reason, &status);
	comes_back(SNEK_MOQ_WIRE_KIND_AUTH_ERROR, snek_moq_wire_Message_new_auth_error(refusal, &status));
	snek_moq_String_free(reason);
	snek_moq_wire_AuthError_free(refusal);

	snek_moq_wire_Read *read;
	snek_moq_wire_ReadError error;
	CHECK(!snek_moq_wire_read(version, SNEK_MOQ_WIRE_KIND_GROUP, view(""), &read, &error, &status));
	CHECK(status == 0 && error.tag == SNEK_MOQ_WIRE_READERROR_SHORT);
}

// The payload is large, so that one more copy of it shows.
#define LARGE 5000
static void between_crates(void) {
	at = "between crates";
	// `mux` takes an Annex B unit and gives a new value, of a length and the unit.
	static uint8_t unit[LARGE] = {0, 0, 1, 0x65};
	memset(unit + 4, 7, sizeof unit - 4);
	snek_moq_Bytes *prefixed;
	snek_moq_mux_NalError nal_error;
	CHECK(snek_moq_mux_to_length_prefixed(snek_moq_Bytes_view(unit, sizeof unit), &prefixed, &nal_error, &status));
	const snek_moq_Bytes_ref made = snek_moq_Bytes_as_ref(prefixed, &status);
	CHECK(status == 0 && made.len == sizeof unit + 1);

	// It moves into a message of `wire`, and stays where it is.
	count_allocations(LARGE);
	snek_moq_wire_Message *message = datagram(prefixed);
	const snek_moq_wire_Datagram_ref inside =
		snek_moq_wire_Message_get_datagram(snek_moq_wire_Message_as_ref(message), &status);
	const snek_moq_Bytes_ref payload = snek_moq_wire_Datagram_get_payload(inside, &status);
	CHECK(status == 0 && payload.ptr == made.ptr && payload.len == made.len && larges == 0);

	// What `wire` writes, `slab` takes as it is, and only copies into its slab. That is all of the bytes, so nothing more was
	// allocated for them.
	snek_moq_Bytes *bytes;
	snek_moq_wire_EncodeError write_error;
	CHECK(snek_moq_wire_write(version, message, &bytes, &write_error, &status) && status == 0);
	snek_moq_wire_Message_free(message);
	snek_moq_slab_Cache *cache = snek_moq_slab_Cache_new(1 << 16, 4, 1 << 20);
	const snek_moq_option_slab_TrackId track = snek_moq_slab_Cache_open(cache, &status);
	CHECK(track.some && status == 0);
	const snek_moq_option_slab_GroupId group = snek_moq_slab_Cache_begin(cache, track.value, &status);
	CHECK(group.some && status == 0);
	CHECK(snek_moq_slab_Cache_push(cache, group.value, view("frame"), &status) && status == 0);
	count_allocations(LARGE);
	CHECK(snek_moq_slab_Cache_push(cache, group.value, snek_moq_Bytes_as_ref(bytes, &status), &status) && status == 0);
	CHECK(larges == 0);

	const snek_moq_slab_Cache_ref lent = snek_moq_slab_Cache_as_ref(cache);
	CHECK(SAME(snek_moq_slab_Cache_chunk(lent, group.value, 0, &status), "frame", 5) && status == 0);
	// `wire` reads the message where the cache has it. Only the payload is copied, into the message.
	const snek_moq_option_slab_Frame frame = snek_moq_slab_Cache_frame(lent, group.value, 1, &status);
	CHECK(frame.some && snek_moq_slab_Frame_end(frame.value) == snek_moq_slab_Frame_first(frame.value) + 1);
	const snek_moq_Bytes_ref chunk =
		snek_moq_slab_Cache_chunk(lent, group.value, snek_moq_slab_Frame_first(frame.value), &status);
	count_allocations(LARGE);
	snek_moq_wire_Read *read;
	snek_moq_wire_ReadError read_error;
	CHECK(snek_moq_wire_read(version, SNEK_MOQ_WIRE_KIND_DATAGRAM, chunk, &read, &read_error, &status) && status == 0);
	CHECK(larges == 1);
	snek_moq_wire_Read_free(read);
	snek_moq_slab_Cache_free(cache);
	snek_moq_Bytes_free(bytes);
}

int main(void) {
	messages();
	between_crates();
}
