// What only a package of `mir2llvm` has. `web.rs` compiles it as `own.mts` beside a package, and runs it in each engine.
import type { Api, Region } from "./index.mjs";

/** Checks one text, and frees all that it took at once. */
export function request(api: Api, bytes: Uint8Array): string {
	const input: Region = api.reserve(bytes.length);
	input.bytes.set(bytes);
	const shown: string = api.arena(() => {
		const text = api.types.String.make(new TextDecoder().decode(input.bytes));
		const view: Uint8Array = api.view(text);
		return new TextDecoder().decode(view.slice());
	});
	api.release(input);
	return shown;
}

function invalid(api: Api) {
	// @ts-expect-error a region is no handle
	api.view(api.reserve(1));
	// @ts-expect-error a handle is no region
	api.release(api.types.String.make(""));
	// @ts-expect-error it gives what the function gives
	const wrong: string = api.arena(() => 1);
}
