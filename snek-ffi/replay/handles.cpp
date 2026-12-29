// C++ misuse and lifetime checks for the opaque C ABI.

#include "boundary.hpp"
#include "test.h"

#include <type_traits>

#define THROWS(call, expected) \
	do { bool _thrown = false; try { (void)(call); } catch (const snek::error &_e) { _thrown = true; CHECK(_e.status() == (expected)); } CHECK(_thrown); } while (0)

using boundary::Bytes, boundary::Journal;

static_assert(!std::is_copy_constructible_v<Journal>);
static_assert(std::is_trivially_copyable_v<boundary::Bytes_ref>);

static void checks() {
	Journal journal = Journal::new_();
	journal.push(7);
	auto bytes = journal.as_ref().bytes();
	CHECK(SAME(bytes, "\7", 1));
	auto held = bytes.hold();
	THROWS(journal.push(8), SNEK_STATUS_BORROWED);
	CHECK(held.span().size() == 1 && held.span()[0] == 7);

	uint8_t own[] = {1, 2, 3};
	auto view = Bytes::view(std::span<const uint8_t>(own));
	auto view_held = view.hold();
	CHECK(view.size() == 3 && view_held.span()[1] == 2);
	auto mut = Bytes::view_mut(std::span<uint8_t>(own));
	CHECK(mut.size() == 3);
	auto mut_held = mut.hold();
	CHECK(mut_held.span().size() == 3);
	CHECK(own[0] == 1);
}

int main() {
	at = "runtime";
	RUNTIME(boundary, BOUNDARY_CONTRACT);
	at = "opaque C++";
	checks();
}
