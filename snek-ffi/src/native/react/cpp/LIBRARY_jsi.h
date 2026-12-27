// Written by `snek ffi`. Do not edit.
#pragma once

#include <jsi/jsi.h>

namespace LIBRARY_jsi {

/// Makes each native function of the library a property of `exports`, for this runtime and this thread. An engine that isn't React
/// Native's calls this too.
void install(facebook::jsi::Runtime &rt, const facebook::jsi::Object &exports);

} // namespace LIBRARY_jsi
