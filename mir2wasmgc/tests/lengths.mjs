// Asks for blocks and lends slices that are too long.
//
//     run.mjs lengths.mjs JSON
//
// JSON has two modules, one whose `asks` allocates that many bytes, and `varint`.

const said = (run) => {
	try {
		run();
		return "fine";
	} catch (error) {
		// Each engine has other words for it.
		return error instanceof WebAssembly.RuntimeError && /unreachable/i.test(error.message) ? "unreachable" : String(error);
	}
};

export async function main([given], host) {
	const load = async (file) => (await WebAssembly.instantiate(await host.bytes(file))).instance.exports;
	const [{ asks }, own] = await Promise.all(JSON.parse(given).map(load));
	return {
		asked: [8n, 1n << 31n, (1n << 32n) + 8n].map((it) => asks(it)),
		lent: [4, -1, 2 ** 31].map((it) => said(() => own.size(own.heap.value, it))),
	};
}
