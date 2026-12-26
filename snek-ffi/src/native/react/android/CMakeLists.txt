# Written by `snek ffi`: React Native's module `MODULE`, which autolinking builds into the app. Do not edit.
cmake_minimum_required(VERSION 3.13)
project(snek_LIBRARY LANGUAGES CXX)

if(ANDROID_ABI STREQUAL "arm64-v8a")
	set(target android-arm64)
elseif(ANDROID_ABI STREQUAL "x86_64")
	set(target android-x64)
else()
	message(FATAL_ERROR "LIBRARY has no library for ${ANDROID_ABI}, only for arm64-v8a and x86_64: set reactNativeArchitectures to those")
endif()

add_library(snek_LIBRARY STATIC ../cpp/LIBRARY_jsi.cpp ../cpp/MODULEModule.cpp)
set_target_properties(snek_LIBRARY PROPERTIES CXX_STANDARD 20 CXX_STANDARD_REQUIRED ON CXX_EXTENSIONS OFF)
target_include_directories(snek_LIBRARY PUBLIC ../cpp)
target_link_libraries(snek_LIBRARY jsi reactnative react_codegen_MODULESpec
	${CMAKE_CURRENT_SOURCE_DIR}/../libs/${target}/libLIBRARY.a)
