// Written by `snek ffi`. Do not edit.
#pragma once

#include <MODULESpecJSI.h>

#include <memory>

namespace facebook::react {

/// React Native's module `MODULE`, by which the package's `load` gets the native functions.
class MODULEModule : public NativeMODULECxxSpec<MODULEModule> {
public:
	explicit MODULEModule(::std::shared_ptr<CallInvoker> invoker);

	bool install(jsi::Runtime &rt, jsi::Object exports);
};

} // namespace facebook::react
