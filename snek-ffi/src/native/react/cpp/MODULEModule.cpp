// Written by `snek ffi`. Do not edit.
#include "MODULEModule.h"

#include "LIBRARY_jsi.h"

namespace facebook::react {

MODULEModule::MODULEModule(::std::shared_ptr<CallInvoker> invoker) : NativeMODULECxxSpec(::std::move(invoker)) {}

bool MODULEModule::install(jsi::Runtime &rt, jsi::Object exports) {
	::LIBRARY_jsi::install(rt, exports);
	return true;
}

} // namespace facebook::react
