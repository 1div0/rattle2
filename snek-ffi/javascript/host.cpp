// host SCRIPT [ARGUMENT]...
//
// Runs a bundled script in Hermes, as React Native does, twice, each time in a new runtime, as a reload does. The packages that `snek
// ffi` writes for React Native find their modules as `globalThis.modules.NAME`, here without React Native. The script has:
// - `arguments`, `read(path)`, which gives a file's text or `undefined`, `print(text)`, and `collect()`, which collects garbage.
// - `elsewhere(run)`, which calls `run` on another thread while this one waits, and gives what it gave or throws what it threw.
// - `now()`, in milliseconds.
//
// It has to set `globalThis.done` before its promises run out. All libraries are in one program, whose names may not clash.

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <exception>
#include <fstream>
#include <memory>
#include <optional>
#include <sstream>
#include <string>
#include <thread>

#include <hermes/hermes.h>
#include <jsi/instrumentation.h>
#include <jsi/jsi.h>

#include "kept_jsi.h"
#include "moq_wire_jsi.h"
#include "slab_jsi.h"

namespace jsi = facebook::jsi;

namespace {

::std::optional<::std::string> read(const ::std::string &path) {
	::std::ifstream file(path, ::std::ios::binary);
	if (!file) {
		return ::std::nullopt;
	}
	::std::stringstream text;
	text << file.rdbuf();
	return text.str();
}

void define(jsi::Runtime &rt, jsi::Object &on, const char *name, jsi::HostFunctionType run) {
	on.setProperty(rt, name, jsi::Function::createFromHostFunction(rt, jsi::PropNameID::forAscii(rt, name), 1, ::std::move(run)));
}

template <class F>
void module(jsi::Runtime &rt, jsi::Object &all, const char *name, F install) {
	jsi::Object it(rt);
	define(rt, it, "install", [install](jsi::Runtime &rt, const jsi::Value &, const jsi::Value *given, size_t) {
		install(rt, given[0].asObject(rt));
		return jsi::Value(true);
	});
	all.setProperty(rt, name, it);
}

bool run(const ::std::string &name, const ::std::string &source, int count, char **arguments) {
	auto config = hermes::vm::RuntimeConfig::Builder().withMicrotaskQueue(true).build();
	auto runtime = facebook::hermes::makeHermesRuntime(config);
	jsi::Runtime &rt = *runtime;
	jsi::Object global = rt.global();
	jsi::Array given(rt, static_cast<size_t>(count));
	for (int i = 0; i < count; i++) {
		given.setValueAtIndex(rt, static_cast<size_t>(i), jsi::String::createFromUtf8(rt, arguments[i]));
	}
	global.setProperty(rt, "arguments", given);
	define(rt, global, "read", [](jsi::Runtime &rt, const jsi::Value &, const jsi::Value *given, size_t) {
		auto text = read(given[0].asString(rt).utf8(rt));
		return text ? jsi::Value(jsi::String::createFromUtf8(rt, *text)) : jsi::Value();
	});
	define(rt, global, "print", [](jsi::Runtime &rt, const jsi::Value &, const jsi::Value *given, size_t) {
		::std::puts(given[0].asString(rt).utf8(rt).c_str());
		return jsi::Value();
	});
	define(rt, global, "collect", [](jsi::Runtime &rt, const jsi::Value &, const jsi::Value *, size_t) {
		rt.instrumentation().collectGarbage("test");
		return jsi::Value();
	});
	define(rt, global, "now", [](jsi::Runtime &, const jsi::Value &, const jsi::Value *, size_t) {
		auto since = ::std::chrono::steady_clock::now().time_since_epoch();
		return jsi::Value(::std::chrono::duration<double, ::std::milli>(since).count());
	});
	define(rt, global, "elsewhere", [](jsi::Runtime &rt, const jsi::Value &, const jsi::Value *given, size_t) {
		jsi::Function run = given[0].asObject(rt).asFunction(rt);
		jsi::Value gave;
		::std::exception_ptr thrown;
		::std::thread([&] {
			try {
				gave = run.call(rt);
			} catch (...) {
				thrown = ::std::current_exception();
			}
		}).join();
		if (thrown) {
			::std::rethrow_exception(thrown);
		}
		return gave;
	});
	jsi::Object modules(rt);
	module(rt, modules, "SnekKept", kept_jsi::install);
	module(rt, modules, "SnekSlab", slab_jsi::install);
	module(rt, modules, "SnekMoqWire", moq_wire_jsi::install);
	global.setProperty(rt, "modules", modules);
	try {
		rt.evaluateJavaScript(::std::make_shared<jsi::StringBuffer>(source), name);
		rt.drainMicrotasks();
	} catch (const jsi::JSError &error) {
		::std::fprintf(stderr, "%s\n%s\n", error.getMessage().c_str(), error.getStack().c_str());
		return false;
	}
	jsi::Value done = global.getProperty(rt, "done");
	return done.isBool() && done.getBool();
}

} // namespace

int main(int count, char **arguments) {
	if (count < 2) {
		::std::fputs("usage: host SCRIPT [ARGUMENT]...\n", stderr);
		return 2;
	}
	auto source = read(arguments[1]);
	if (!source) {
		::std::fprintf(stderr, "%s: no such file\n", arguments[1]);
		return 2;
	}
	for (int i = 0; i < 2; i++) {
		if (!run(arguments[1], *source, count - 2, arguments + 2)) {
			return 1;
		}
	}
	return 0;
}
