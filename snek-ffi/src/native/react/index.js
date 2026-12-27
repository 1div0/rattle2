// The API over React Native's module `MODULE`.
import "./engine.js";
import native from "./specs/NativeMODULE";
import table from "./index.json";
import { bindNative } from "./native.js";

// A runtime has the functions once.
let functions;

export async function load() {
	if (!functions) {
		const made = {};
		native.install(made);
		functions = made;
	}
	return bindNative(functions, table);
}
