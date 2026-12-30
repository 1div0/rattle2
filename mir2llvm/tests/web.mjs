// Replays Rattle's recordings through a web package of `mir2llvm`, and looks for what its binding leaves behind.
//
//     mir2llvm/tests/run/run.mjs mir2llvm/tests/web.mjs JSON
//
// The harness is the web backend's, as both bindings have the same calls. JSON says which part to `run`, and what that needs.
import { Values, replay } from "./replay.mjs";
import { Web, main as checks } from "./shared.mjs";
import { arrays } from "./web/arrays.mjs";
import { binding, borrows, exhausted, kept, lends, rounds, started, trapped, words } from "./web/binding.mjs";
import { operators } from "./web/operators.mjs";
import { runtime } from "./web/runtime.mjs";

const isFloat = (t) => /(single|double)$/.test(t);

/** The harness for a description whose variants have no constructors in the module, which keeps each handle to dispose of it. */
export class Linear extends Web {
	constructor(api, description) {
		let next = 0;
		for (const t of description.types) for (const it of t.enum ?? (t.struct ? [t.struct] : [])) it.make = next++;
		const handles = [];
		const kept = (it) => {
			if (typeof it?.[Symbol.dispose] === "function") handles.push(it);
			return it;
		};
		// The typed methods in the tree call the same functions, so their results are kept by `call` below.
		super(
			{
				...api,
				make: (...args) => kept(api.make(...args)),
				duplicate: (it) => kept(api.duplicate(it)),
				copyIn: (...args) => kept(api.copyIn(...args)),
				split(token) {
					const it = api.split(token);
					it.fields.forEach(kept);
					return it;
				},
				copyOut(token) {
					const it = api.copyOut(token);
					if (Array.isArray(it)) it.forEach(kept);
					return it;
				},
			},
			description,
		);
		this.kept = kept;
		this.handles = handles;
		this.hasArena = description.arena;
	}

	call(path, ...args) {
		return super.call(path, ...args).map(this.kept);
	}

	// A kind without parts is a string here, and so has a `slice` that is no list.
	take(of, json) {
		return isFloat(this.types[of]) ? Values.prototype.take.call(this, of, json) : super.take(of, json);
	}

	show(of, values, wanted) {
		return isFloat(this.types[of]) ? Values.prototype.show.call(this, of, values, wanted) : super.show(of, values, wanted);
	}

	// A line has the bits of a float.
	argument(parameter, json) {
		const { of, lent } = parameter;
		const element = lent === null ? undefined : this.types[this.memories[lent].of];
		if (!isFloat(element)) return super.argument(parameter, json);
		const Bits = element.endsWith("single") ? Uint32Array : BigUint64Array;
		const from = Bits.from(json, Bits === Uint32Array ? Number : BigInt);
		this.next = Math.ceil(this.next / 8) * 8;
		const region = this.own.region(this.next, from.byteLength);
		this.next += from.byteLength;
		region.bytes.set(new Uint8Array(from.buffer));
		const after = () => Array.from(new Bits(region.bytes.slice().buffer), (it) => (typeof it === "bigint" ? String(it) : it));
		return { given: [region], after };
	}

	// One case is a request that keeps nothing.
	script(fn, bytes) {
		return this.hasArena ? this.own.arena(() => super.script(fn, bytes)) : super.script(fn, bytes);
	}

	/** Disposes of all that is left, what borrows before what it borrows from. */
	dispose() {
		for (const it of this.handles.reverse()) it[Symbol.dispose]();
		this.own.end();
	}
}

async function replays({ folder, crate, cases, hasCalls, makesWeights }, host) {
	const description = JSON.parse(await host.text(folder + "/index.json"));
	if (makesWeights) {
		// Its recording has a `Weights`, which only its crate makes, so nothing says that it is a slice like the one of samples.
		const taken = (call) => description.functions.find((it) => it.call === call).parameters[0].of;
		const weights = description.types[taken("fir")].enum[1].members[0].of;
		if (description.types[weights] !== "hidden") throw new Error("a description of private fields");
		description.types[weights] = { struct: { name: "", members: [{ name: "all", of: taken("filter_into"), at: 0 }] } };
		description.opaque = [];
	}
	const json = JSON.stringify(description);
	const { api, live } = await started(folder, json, host);
	// The window of `region` stays.
	api.region(0, 0);
	const before = live();
	const values = new Linear(api, description);
	const read = async (file) => (file !== "calls.txt" || hasCalls ? host.text(crate + "/mir/" + file) : undefined);
	const seen = await replay(values, description.functions, read, cases);
	values.dispose();
	return { ...seen, uncalled: seen.uncalled.length, left: live() - before };
}

/** The recorded calls of these exports alone, whose values have fixed-size arrays. */
async function recorded({ folder, crate }, host) {
	const json = await host.text(folder + "/index.json");
	const description = JSON.parse(json);
	const { api, live } = await started(folder, json, host);
	// The window of `region` stays.
	api.region(0, 0);
	const before = live();
	const values = new Linear(api, description);
	const calls = new Set(description.functions.map((it) => it.call));
	const lines = (await host.text(crate + "/mir/calls.txt")).split("\n").filter((it) => it && calls.has(JSON.parse(it).call));
	const read = async (file) => (file === "calls.txt" ? lines.join("\n") + "\n" : undefined);
	const seen = await replay(values, description.functions, read, []);
	values.dispose();
	return { ...seen, left: live() - before };
}

/** The checks of the web backend's own harness, for which each variant needs the number that its own description has. */
function shared(given, host) {
	const text = async (path) => {
		const it = await host.text(path);
		if (!path.endsWith("/index.json")) return it;
		const description = JSON.parse(it);
		let next = 0;
		for (const t of description.types) for (const it of t.enum ?? (t.struct ? [t.struct] : [])) it.make = next++;
		return JSON.stringify(description);
	};
	return checks([JSON.stringify(given)], { ...host, text });
}

export function main([input], host) {
	const { run, ...given } = JSON.parse(input);
	return { replay: replays, recorded, arrays, operators, runtime, binding, borrows, lends, exhausted, kept, trapped, rounds, words, shared }[run](given, host);
}
