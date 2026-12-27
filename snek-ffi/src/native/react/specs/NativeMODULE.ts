// Written by `snek ffi`: what React Native's codegen reads of the module `MODULE`. Do not edit.
import type { TurboModule } from "react-native";
import { TurboModuleRegistry } from "react-native";

export interface Spec extends TurboModule {
	install(exports: Object): boolean;
}

export default TurboModuleRegistry.getEnforcing<Spec>("MODULE");
