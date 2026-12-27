const said = (run) => {
	try {
		run();
		return "fine";
	} catch (error) {
		if (error instanceof WebAssembly.RuntimeError) {
			return /unreachable/i.test(error.message) ? "unreachable" : "trap";
		}
		return String(error);
	}
};

export async function main([file], host) {
	const { instance } = await WebAssembly.instantiate(await host.bytes(file));
	return {
		dangling: said(() => instance.exports.distance_dangling()),
		distinct: said(() => instance.exports.distance_distinct()),
		field: said(() => instance.exports.distance_field()),
		misaligned: said(() => instance.exports.offset_misaligned(4n, 4n)),
		oversized: said(() => instance.exports.oversized_object_copy()),
	};
}
