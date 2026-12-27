// Written by `snek ffi`: how autolinking builds the module `MODULE` for Android. Do not edit.
module.exports = {
	dependency: {
		platforms: {
			android: {
				cxxModuleCMakeListsModuleName: "snek_LIBRARY",
				cxxModuleCMakeListsPath: "CMakeLists.txt",
				cxxModuleHeaderName: "MODULEModule",
			},
		},
	},
};
