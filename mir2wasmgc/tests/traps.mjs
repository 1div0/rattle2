const said = (run) => {
	try {
		run();
		return "fine";
	} catch (error) {
		return error instanceof WebAssembly.RuntimeError && /unreachable/i.test(error.message)
			? "unreachable"
			: String(error);
	}
};

export async function main([given], host) {
	const found = [];
	for (const file of JSON.parse(given)) {
		const { instance } = await WebAssembly.instantiate(await host.bytes(file));
		found.push({
			dangling: said(() => instance.exports.distance_dangling()),
			distinct: said(() => instance.exports.distance_distinct()),
		});
	}
	return found;
}
