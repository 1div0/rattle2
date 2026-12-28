// The functions of Node-API that the addon of a library calls, over JSI: so React Native runs the same proven glue as Node does, and only
// this file is its own. `snek ffi` copies it into each package. A file there defines SNEK_NAME(name) as the name in its library, so
// that two of them can be in one app.
//
// - A `napi_value` is the address of a `jsi::Value`: an argument, or one that `World::values` has until the call ends.
// - Nothing throws through the library's code. What JavaScript throws stays in `World::raised`, and is thrown once that returned.
// - An engine may collect a handle on a thread of its own. So what that had waits in `Lost` for the next call, which drops it on
//   JavaScript's thread, or for the end of the runtime.
// - Only the thread that installed the library may call it. Any other gets an error before the call looks at anything.

#include <jsi/jsi.h>

#include <atomic>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <limits>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <thread>
#include <utility>
#include <vector>

namespace SNEK_NAME(jsi) {

namespace jsi = facebook::jsi;

struct World;
struct Info;
using Js = const jsi::Value *;
using Callback = Js (*)(World *, Info *);
using End = void (*)(World *, void *, void *);

// As Node-API numbers them.
enum Status : ::std::int32_t { ok = 0, invalid = 1, expected_number = 6, failure = 9, pending = 10, expected_bigint = 17 };
enum Type : ::std::int32_t { undefined, null, boolean, number, string, symbol, object, function, external, bigint };
constexpr ::std::int32_t uint8_array = 1;

// What JavaScript lost, until its own thread drops it.
class Lost {
public:
	void add(void *data, End end) noexcept {
		::std::lock_guard<::std::mutex> lock(mutex);
		all.emplace_back(data, end);
		has_some.store(true, ::std::memory_order_release);
	}

	void drop() noexcept {
		if (!has_some.load(::std::memory_order_acquire)) {
			return;
		}
		::std::vector<::std::pair<void *, End>> mine;
		{
			::std::lock_guard<::std::mutex> lock(mutex);
			mine.swap(all);
			has_some.store(false, ::std::memory_order_relaxed);
		}
		for (auto &[data, end] : mine) {
			end(nullptr, data, nullptr);
		}
	}

	Lost() = default;
	Lost(const Lost &) = delete;
	Lost &operator=(const Lost &) = delete;
	// The runtime ended, and with it all that could still lose something.
	~Lost() { drop(); }

private:
	::std::mutex mutex;
	::std::vector<::std::pair<void *, End>> all;
	::std::atomic<bool> has_some{false};
};

// What an external has. JavaScript can't copy one to another object, or make one.
struct Held final : jsi::NativeState {
	explicit Held(::std::shared_ptr<Lost> lost) : lost(::std::move(lost)) {}
	Held(const Held &) = delete;
	Held &operator=(const Held &) = delete;
	~Held() override {
		if (data != nullptr) {
			lost->add(data, end);
		}
	}

	::std::shared_ptr<Lost> lost;
	void *data = nullptr;
	End end = nullptr;
	::std::uint64_t tag[2] = {0, 0};
	bool is_tagged = false;
};

struct Bytes final : jsi::MutableBuffer {
	// Without zeros, as the library writes all of it before JavaScript has it.
	explicit Bytes(::std::size_t len) : len(len), at(new ::std::uint8_t[len]) {}
	::std::size_t size() const override { return len; }
	::std::uint8_t *data() override { return at.get(); }

	::std::size_t len;
	::std::unique_ptr<::std::uint8_t[]> at;
};

struct Info {
	Js arguments;
	::std::size_t count;
};

// The library in one runtime, which has it as its data. So its values go before the heap that they are in.
struct World {
	jsi::Runtime *rt;
	::std::thread::id js = ::std::this_thread::get_id();
	::std::shared_ptr<Lost> lost = ::std::make_shared<Lost>();
	::std::deque<jsi::Value> values;
	::std::optional<jsi::Value> raised;
	const jsi::Value none;

	// Taken before a program could change them, as the addresses of bytes come of the last four.
	jsi::Function to_bigint, make_error, make_type_error, make_range_error, make_uint8;
	jsi::Value uint8;
	jsi::Function get_kind, get_buffer, get_offset, get_length;

	explicit World(jsi::Runtime &rt)
	    : rt(&rt), to_bigint(global(rt, "BigInt")), make_error(global(rt, "Error")), make_type_error(global(rt, "TypeError")),
	      make_range_error(global(rt, "RangeError")), make_uint8(global(rt, "Uint8Array")), uint8(jsi::String::createFromAscii(rt, "Uint8Array")),
	      get_kind(getter(rt, global(rt, "Symbol").getProperty(rt, "toStringTag"))), get_buffer(getter(rt, "buffer")),
	      get_offset(getter(rt, "byteOffset")), get_length(getter(rt, "byteLength")) {}

	Js keep(jsi::Value value) {
		values.push_back(::std::move(value));
		return &values.back();
	}

private:
	static jsi::Function global(jsi::Runtime &rt, const char *name) { return rt.global().getPropertyAsFunction(rt, name); }

	static jsi::Function getter(jsi::Runtime &rt, const char *name) {
		return getter(rt, jsi::Value(jsi::String::createFromAscii(rt, name)));
	}

	// One of those that all typed arrays share, which refuses anything else, whatever that says it is.
	static jsi::Function getter(jsi::Runtime &rt, const jsi::Value &name) {
		jsi::Object object = rt.global().getPropertyAsObject(rt, "Object");
		jsi::Value own = global(rt, "Uint8Array").getProperty(rt, "prototype");
		jsi::Value shared = object.getPropertyAsFunction(rt, "getPrototypeOf").call(rt, own);
		jsi::Value found = object.getPropertyAsFunction(rt, "getOwnPropertyDescriptor").call(rt, shared, name);
		return found.asObject(rt).getPropertyAsFunction(rt, "get");
	}
};

// The values that a call made, which end with it. One in another, as a getter may make, leaves the outer one's alone.
class Scope {
public:
	Scope(World &world, jsi::Runtime &rt) : world(world), before(::std::exchange(world.rt, &rt)), count(world.values.size()) {}
	Scope(const Scope &) = delete;
	Scope &operator=(const Scope &) = delete;
	~Scope() {
		while (world.values.size() > count) {
			world.values.pop_back();
		}
		world.rt = before;
	}

	// Throws what the library's code left to throw.
	void check() {
		if (world.raised) {
			jsi::Value it = ::std::move(*world.raised);
			world.raised.reset();
			throw jsi::JSError(*world.rt, ::std::move(it));
		}
	}

private:
	World &world;
	jsi::Runtime *before;
	::std::size_t count;
};

// Runs `f`, of which no exception leaves.
template <class F>
::std::int32_t guard(World *world, F &&f) noexcept {
	if (world->raised) {
		return pending;
	}
	try {
		return f(*world->rt);
	} catch (const jsi::JSError &error) {
		world->raised.emplace(*world->rt, error.value());
		return pending;
	} catch (...) {
		return failure;
	}
}

inline ::std::shared_ptr<Held> held(jsi::Runtime &rt, Js js) {
	if (!js->isObject()) {
		return nullptr;
	}
	jsi::Object it = js->getObject(rt);
	return it.hasNativeState<Held>(rt) ? it.getNativeState<Held>(rt) : nullptr;
}

inline ::std::int32_t make(World *world, jsi::Function &constructor, Js message, Js *out) noexcept {
	return guard(world, [&](jsi::Runtime &rt) {
		*out = world->keep(constructor.callAsConstructor(rt, jsi::Value(rt, *message)));
		return ok;
	});
}

// The one key of this library's `World`, by an address that nothing else in the process has.
inline jsi::UUID key() {
	static const char self = 0;
	auto at = static_cast<::std::uint64_t>(reinterpret_cast<::std::uintptr_t>(&self));
	return jsi::UUID(0x736e656b, 0x0001, 0x4a53, 0x4900, at & 0xffffffffffffULL);
}

} // namespace SNEK_NAME(jsi)

extern "C" {

#define SNEK_API(name) __attribute__((visibility("hidden"))) ::std::int32_t SNEK_NAME(name)
#define SNEK_USE using namespace SNEK_NAME(jsi)

const facebook::jsi::Value *SNEK_NAME(napi_register_module_v1)(SNEK_NAME(jsi)::World *, const facebook::jsi::Value *);

SNEK_API(napi_get_cb_info)(SNEK_NAME(jsi)::World *world, SNEK_NAME(jsi)::Info *info, ::std::size_t *count,
                           const facebook::jsi::Value **arguments, const facebook::jsi::Value **, void **) noexcept {
	for (::std::size_t i = 0; i < *count; i++) {
		arguments[i] = i < info->count ? &info->arguments[i] : &world->none;
	}
	*count = info->count;
	return 0;
}

SNEK_API(napi_create_function)(SNEK_NAME(jsi)::World *world, const char *name, ::std::size_t len, SNEK_NAME(jsi)::Callback call,
                               void *, const facebook::jsi::Value **out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		auto id = jsi::PropNameID::forAscii(rt, name, len);
		// The runtime has the world for as long as it can call this.
		auto run = [world, call](jsi::Runtime &rt, const jsi::Value &, const jsi::Value *arguments, ::std::size_t count) {
			if (::std::this_thread::get_id() != world->js) {
				throw jsi::JSError(rt, "a native library is called on another thread than the one that loaded it");
			}
			world->lost->drop();
			Scope scope(*world, rt);
			Info info{arguments, count};
			Js result = call(world, &info);
			scope.check();
			return result == nullptr ? jsi::Value() : jsi::Value(rt, *result);
		};
		*out = world->keep(jsi::Function::createFromHostFunction(rt, id, 0, ::std::move(run)));
		return ok;
	});
}

SNEK_API(napi_set_named_property)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *of, const char *name,
                                  const facebook::jsi::Value *value) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		of->asObject(rt).setProperty(rt, name, *value);
		return ok;
	});
}

SNEK_API(napi_typeof)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *js, ::std::int32_t *out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		if (js->isUndefined()) *out = undefined;
		else if (js->isNull()) *out = null;
		else if (js->isBool()) *out = boolean;
		else if (js->isNumber()) *out = number;
		else if (js->isString()) *out = string;
		else if (js->isSymbol()) *out = symbol;
		else if (js->isBigInt()) *out = bigint;
		else if (held(rt, js) != nullptr) *out = external;
		else *out = js->getObject(rt).isFunction(rt) ? function : object;
		return ok;
	});
}

SNEK_API(napi_get_null)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value **out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &) {
		*out = world->keep(jsi::Value::null());
		return ok;
	});
}

SNEK_API(napi_get_boolean)(SNEK_NAME(jsi)::World *world, bool value, const facebook::jsi::Value **out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &) {
		*out = world->keep(jsi::Value(value));
		return ok;
	});
}

SNEK_API(napi_get_value_bool)(SNEK_NAME(jsi)::World *, const facebook::jsi::Value *js, bool *out) noexcept {
	SNEK_USE;
	if (!js->isBool()) {
		return invalid;
	}
	*out = js->getBool();
	return ok;
}

SNEK_API(napi_create_double)(SNEK_NAME(jsi)::World *world, double value, const facebook::jsi::Value **out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &) {
		*out = world->keep(jsi::Value(value));
		return ok;
	});
}

SNEK_API(napi_get_value_double)(SNEK_NAME(jsi)::World *, const facebook::jsi::Value *js, double *out) noexcept {
	SNEK_USE;
	if (!js->isNumber()) {
		return expected_number;
	}
	*out = js->getNumber();
	return ok;
}

// Without its fraction, 0 for what isn't finite, and the nearest one for a number out of range, as Node-API has it.
SNEK_API(napi_get_value_int64)(SNEK_NAME(jsi)::World *, const facebook::jsi::Value *js, ::std::int64_t *out) noexcept {
	SNEK_USE;
	if (!js->isNumber()) {
		return expected_number;
	}
	double value = js->getNumber();
	if (!::std::isfinite(value)) {
		*out = 0;
	} else if (value >= 9223372036854775808.0) {
		*out = ::std::numeric_limits<::std::int64_t>::max();
	} else if (value <= -9223372036854775808.0) {
		*out = ::std::numeric_limits<::std::int64_t>::min();
	} else {
		*out = static_cast<::std::int64_t>(value);
	}
	return ok;
}

// Of at most two words, as the library has no larger ones. JSI makes one of more than 64 bits only from its digits.
SNEK_API(napi_create_bigint_words)(SNEK_NAME(jsi)::World *world, ::std::int32_t is_negative, ::std::size_t count,
                                   const ::std::uint64_t *words, const facebook::jsi::Value **out) noexcept {
	SNEK_USE;
	if (count > 2) {
		return invalid;
	}
	return guard(world, [&](jsi::Runtime &rt) {
		::std::uint64_t low = count > 0 ? words[0] : 0, high = count > 1 ? words[1] : 0;
		if (high == 0 && is_negative == 0) {
			*out = world->keep(jsi::BigInt::fromUint64(rt, low));
			return ok;
		}
		if (high == 0 && low <= ::std::uint64_t{1} << 63) {
			*out = world->keep(jsi::BigInt::fromInt64(rt, static_cast<::std::int64_t>(0 - low)));
			return ok;
		}
		char digits[40];
		char *at = digits + sizeof digits;
		for (auto rest = static_cast<unsigned __int128>(high) << 64 | low; rest != 0; rest /= 10) {
			*--at = static_cast<char>('0' + static_cast<int>(rest % 10));
		}
		if (is_negative != 0) {
			*--at = '-';
		}
		auto text = jsi::String::createFromAscii(rt, at, static_cast<::std::size_t>(digits + sizeof digits - at));
		*out = world->keep(world->to_bigint.call(rt, text));
		return ok;
	});
}

SNEK_API(napi_get_value_bigint_words)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *js, ::std::int32_t *is_negative,
                                      ::std::size_t *count, ::std::uint64_t *words) noexcept {
	SNEK_USE;
	if (!js->isBigInt()) {
		return expected_bigint;
	}
	return guard(world, [&](jsi::Runtime &rt) {
		jsi::BigInt it = js->getBigInt(rt);
		::std::size_t room = *count;
		if (it.isUint64(rt)) {
			::std::uint64_t value = it.getUint64(rt);
			*is_negative = 0;
			*count = value == 0 ? 0 : 1;
			if (room > 0) {
				words[0] = value;
			}
			return ok;
		}
		if (it.isInt64(rt)) {
			*is_negative = 1;
			*count = 1;
			if (room > 0) {
				words[0] = 0 - static_cast<::std::uint64_t>(it.getInt64(rt));
			}
			return ok;
		}
		::std::string digits = it.toString(rt, 16).utf8(rt);
		::std::size_t first = digits[0] == '-' ? 1 : 0;
		*is_negative = static_cast<::std::int32_t>(first);
		*count = (digits.size() - first + 15) / 16;
		for (::std::size_t i = 0; i < room; i++) {
			words[i] = 0;
		}
		for (::std::size_t i = 0; i < digits.size() - first && i / 16 < room; i++) {
			char digit = digits[digits.size() - 1 - i];
			auto value = static_cast<::std::uint64_t>(digit <= '9' ? digit - '0' : (digit | 0x20) - 'a' + 10);
			words[i / 16] |= value << (i % 16 * 4);
		}
		return ok;
	});
}

SNEK_API(napi_create_external)(SNEK_NAME(jsi)::World *world, void *data, SNEK_NAME(jsi)::End end, void *,
                               const facebook::jsi::Value **out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		auto it = ::std::make_shared<Held>(world->lost);
		jsi::Object object(rt);
		object.setNativeState(rt, it);
		*out = world->keep(::std::move(object));
		// Last, as the library keeps the value if anything before fails.
		it->data = data;
		it->end = end;
		return ok;
	});
}

SNEK_API(napi_type_tag_object)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *js, const ::std::uint64_t *tag) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		auto it = held(rt, js);
		if (it == nullptr || it->is_tagged) {
			return invalid;
		}
		it->tag[0] = tag[0];
		it->tag[1] = tag[1];
		it->is_tagged = true;
		return ok;
	});
}

SNEK_API(napi_check_object_type_tag)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *js, const ::std::uint64_t *tag,
                                     bool *out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		auto it = held(rt, js);
		*out = it != nullptr && it->is_tagged && it->tag[0] == tag[0] && it->tag[1] == tag[1];
		return ok;
	});
}

SNEK_API(napi_get_value_external)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *js, void **out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		auto it = held(rt, js);
		if (it == nullptr) {
			return invalid;
		}
		*out = it->data;
		return ok;
	});
}

SNEK_API(napi_create_arraybuffer)(SNEK_NAME(jsi)::World *world, ::std::size_t len, void **data,
                                  const facebook::jsi::Value **out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		auto bytes = ::std::make_shared<Bytes>(len);
		*data = bytes->data();
		*out = world->keep(jsi::ArrayBuffer(rt, ::std::move(bytes)));
		return ok;
	});
}

SNEK_API(napi_is_arraybuffer)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *js, bool *out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		*out = js->isObject() && js->getObject(rt).isArrayBuffer(rt);
		return ok;
	});
}

// JSI has no ArrayBuffer detach operation, so every ArrayBuffer it exposes is attached.
SNEK_API(napi_is_detached_arraybuffer)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *, bool *out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &) {
		*out = false;
		return ok;
	});
}

// Only of all of the buffer, as `copied` asks for it.
SNEK_API(napi_create_typedarray)(SNEK_NAME(jsi)::World *world, ::std::int32_t type, ::std::size_t, const facebook::jsi::Value *buffer,
                                 ::std::size_t offset, const facebook::jsi::Value **out) noexcept {
	SNEK_USE;
	if (type != uint8_array || offset != 0) {
		return invalid;
	}
	return guard(world, [&](jsi::Runtime &rt) {
		*out = world->keep(world->make_uint8.callAsConstructor(rt, jsi::Value(rt, *buffer)));
		return ok;
	});
}

// Of a `Uint8Array` only, which the getters of the engine tell from what only says that it is one.
SNEK_API(napi_get_typedarray_info)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *js, ::std::int32_t *type,
                                   ::std::size_t *len, void **data, const facebook::jsi::Value **buffer, ::std::size_t *offset) noexcept {
	SNEK_USE;
	if (!js->isObject()) {
		return invalid;
	}
	return guard(world, [&](jsi::Runtime &rt) {
		jsi::Object it = js->getObject(rt);
		if (!jsi::Value::strictEquals(rt, world->get_kind.callWithThis(rt, it), world->uint8)) {
			return invalid;
		}
		jsi::Value of = world->get_buffer.callWithThis(rt, it);
		if (!of.isObject() || !of.getObject(rt).isArrayBuffer(rt)) {
			return invalid;
		}
		jsi::ArrayBuffer whole = of.getObject(rt).getArrayBuffer(rt);
		double from = world->get_offset.callWithThis(rt, it).asNumber(), count = world->get_length.callWithThis(rt, it).asNumber();
		auto size = static_cast<double>(whole.size(rt));
		if (!(from >= 0 && count >= 0 && from + count <= size)) {
			return invalid;
		}
		*type = uint8_array;
		*len = static_cast<::std::size_t>(count);
		*offset = static_cast<::std::size_t>(from);
		*data = count == 0 ? nullptr : whole.data(rt) + *offset;
		*buffer = world->keep(::std::move(of));
		return ok;
	});
}

SNEK_API(napi_create_array_with_length)(SNEK_NAME(jsi)::World *world, ::std::size_t len, const facebook::jsi::Value **out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		*out = world->keep(jsi::Array(rt, len));
		return ok;
	});
}

SNEK_API(napi_is_array)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *js, bool *out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		*out = js->isObject() && js->getObject(rt).isArray(rt);
		return ok;
	});
}

SNEK_API(napi_get_array_length)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *js, ::std::uint32_t *out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		if (!js->isObject() || !js->getObject(rt).isArray(rt)) {
			return invalid;
		}
		*out = static_cast<::std::uint32_t>(js->getObject(rt).getArray(rt).size(rt));
		return ok;
	});
}

// Through a property, as JSI refuses a place past the end, which a getter may move.
SNEK_API(napi_get_element)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *array, ::std::uint32_t at,
                           const facebook::jsi::Value **out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		*out = world->keep(array->asObject(rt).getProperty(rt, jsi::Value(static_cast<double>(at))));
		return ok;
	});
}

SNEK_API(napi_set_element)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *array, ::std::uint32_t at,
                           const facebook::jsi::Value *value) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		array->asObject(rt).setProperty(rt, jsi::Value(static_cast<double>(at)), *value);
		return ok;
	});
}

SNEK_API(napi_create_string_utf8)(SNEK_NAME(jsi)::World *world, const char *text, ::std::size_t len,
                                  const facebook::jsi::Value **out) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		*out = world->keep(jsi::String::createFromUtf8(rt, reinterpret_cast<const ::std::uint8_t *>(text), len));
		return ok;
	});
}

SNEK_API(napi_create_type_error)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *, const facebook::jsi::Value *message,
                                 const facebook::jsi::Value **out) noexcept {
	return SNEK_NAME(jsi)::make(world, world->make_type_error, message, out);
}

SNEK_API(napi_create_range_error)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *, const facebook::jsi::Value *message,
                                  const facebook::jsi::Value **out) noexcept {
	return SNEK_NAME(jsi)::make(world, world->make_range_error, message, out);
}

SNEK_API(napi_throw)(SNEK_NAME(jsi)::World *world, const facebook::jsi::Value *error) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		world->raised.emplace(rt, *error);
		return ok;
	});
}

SNEK_API(napi_throw_error)(SNEK_NAME(jsi)::World *world, const char *, const char *message) noexcept {
	SNEK_USE;
	return guard(world, [&](jsi::Runtime &rt) {
		world->raised.emplace(world->make_error.callAsConstructor(rt, jsi::String::createFromAscii(rt, message)));
		return ok;
	});
}

SNEK_API(napi_is_exception_pending)(SNEK_NAME(jsi)::World *world, bool *out) noexcept {
	*out = world->raised.has_value();
	return 0;
}

#undef SNEK_USE
#undef SNEK_API
}

namespace SNEK_NAME(jsi) {

void install(jsi::Runtime &rt, const jsi::Object &exports) {
	auto world = ::std::static_pointer_cast<World>(rt.getRuntimeData(key()));
	if (world == nullptr) {
		world = ::std::make_shared<World>(rt);
		rt.setRuntimeData(key(), world);
	}
	Scope scope(*world, rt);
	SNEK_NAME(napi_register_module_v1)(world.get(), world->keep(jsi::Value(rt, exports)));
	scope.check();
}

} // namespace SNEK_NAME(jsi)
