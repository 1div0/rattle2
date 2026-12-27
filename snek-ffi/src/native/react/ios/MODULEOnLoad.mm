// Written by `snek ffi`: tells React Native of its module `MODULE`, as iOS loads this class. Do not edit.
#import <Foundation/Foundation.h>
#import <ReactCommon/CxxTurboModuleUtils.h>

#import "MODULEModule.h"

@interface MODULEOnLoad : NSObject
@end

@implementation MODULEOnLoad

+ (void)load
{
	facebook::react::registerCxxModuleToGlobalModuleMap(::std::string(facebook::react::MODULEModule::kModuleName),
		[](::std::shared_ptr<facebook::react::CallInvoker> invoker) {
			return ::std::make_shared<facebook::react::MODULEModule>(::std::move(invoker));
		});
}

@end
