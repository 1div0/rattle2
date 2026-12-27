// The API over the Node-API addon beside this file, for Node, Bun and Deno.
import { createRequire } from "node:module";
import { bindNative } from "./native.mjs";

export async function load() {
	const get = createRequire(import.meta.url);
	return bindNative(get("./NAME.node"), get("./index.json"));
}
