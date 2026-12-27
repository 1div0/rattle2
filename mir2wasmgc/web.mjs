// Low-level binding. Load the Wasm and JSON from the same trusted build as this file.
// No raw exports, Wasm values or mutable descriptions escape the instance.
import { bind, check, decode, regions } from "./shared.mjs";

// Loads the Wasm and JSON beside this file, as the native packages of the same crates load theirs.
export async function load() {
	const at = (name) => new URL(name, import.meta.url);
	if (at("").protocol === "file:") {
		const fs = "node:fs/promises";
		const { readFile } = await import(/* webpackIgnore: true */ /* @vite-ignore */ fs);
		return instantiate(await readFile(at("index.wasm")), await readFile(at("index.json"), "utf8"));
	}
	const [wasm, json] = await Promise.all(["index.wasm", "index.json"].map(async (name) => {
		const response = await fetch(at(name));
		if (!response.ok) throw new Error(`${name}: ${response.status}`);
		return response;
	}));
	return instantiate(await wasm.arrayBuffer(), await json.text());
}

function isFloat(t) {
	return t === "single" || t === "double" || t === "maybe_single" || t === "maybe_double";
}

export async function instantiate(wasm, json) {
	if (typeof json !== "string") throw new TypeError("expected index.json as text");
	const description = JSON.parse(json);
	if (description.schema !== 1) throw new Error("unsupported index.json schema");
	if (typeof description.contract !== "string" || !/^[0-9a-f]{16}$/i.test(description.contract))
		throw new Error("invalid index.json ABI contract");
	const { functions, types, memories, bindings, opaque, copy: copyTypes, borrowed, writable } = description;
	const { instance } = await WebAssembly.instantiate(wasm);
	const own = instance.exports;
	const expected = BigInt(`0x${description.contract}`);
	if (typeof own.contract?.value !== "bigint" || BigInt.asUintN(64, own.contract.value) !== expected)
		throw new Error("index.wasm and index.json ABI contract mismatch");
	const exports = new Map();
	for (const fn of functions) {
		fn.scalars = fn.parameters.every(({ of }) => types[of].integer || ["unit", "boolean"].includes(types[of]) || isFloat(types[of]));
		fn.overlap = fn.parameters.length > 1 && fn.parameters.some((p) => p.lent !== null && p.is_changed);
		exports.set(fn.export, fn);
	}
	const handles = new WeakMap();
	const handlePrototype = Object.freeze({
		[Symbol.dispose]() {
			const item = handles.get(this);
			if (item) {
				if (item.loan) item.loan.ended = true;
				handles.delete(this);
			}
		},
	});
	const memory = {
		get buffer() { return own.memory.buffer; },
		grow(bytes) { own.memory.grow(Math.ceil(bytes / 65536)); },
	};
	const { range, highWater, api } = regions(memory, own.heap.value >>> 0);
	let trapped = false;

	function invoke(name, ...args) {
		if (trapped) throw new Error("instance trapped");
		try {
			const result = own[name](...args);
			return result === undefined ? [] : Array.isArray(result) ? result : [result];
		} catch (error) {
			// A trap could leave a mutable argument halfway through a change.
			trapped = true;
			throw error;
		}
	}

	// Bulk copyIn, copyInto, copyOut and decode may grow memory. Reacquire region.bytes
	// afterwards. Staging never reserves space or ends a live temporary region.
	function stage(length, source) {
		const at = Math.ceil(highWater() / 16) * 16;
		const end = at + length;
		if (end > 2 ** 32) throw new RangeError("byte range past 4 GiB");
		const more = end - memory.buffer.byteLength;
		if (more > 0) {
			if (source?.buffer === memory.buffer) source = source.slice();
			memory.grow(more);
		}
		const view = new Uint8Array(memory.buffer, at, length);
		if (source) view.set(source);
		return view;
	}

	const u8 = { integer: [8, false] };
	function bytesOf(source) {
		let bytes;
		if (source instanceof Uint8Array) {
			// Use a plain view before checking a loan. A subclass can override slice
			// (Node's Buffer shares storage) or run user code in an accessor.
			const { buffer, byteOffset, byteLength } = source;
			if (byteLength > 0x7fff_ffff) throw new RangeError("array too long");
			bytes = new Uint8Array(buffer, byteOffset, byteLength);
			// Validation and storage must see the same bytes even with another writer.
			if (!(bytes.buffer instanceof ArrayBuffer)) bytes = bytes.slice();
		} else {
			bytes = Uint8Array.from(source, (it) => {
				check(u8, it);
				return it;
			});
		}
		if (bytes.byteLength > 0x7fff_ffff) throw new RangeError("array too long");
		return bytes;
	}

	function isBytes(memory) {
		const integer = types[memory?.of]?.integer;
		return integer?.[0] === 8 && !integer[1];
	}

	function storeBytes(memory, pointer, bytes) {
		const length = bytes.byteLength;
		if (!length) return;
		if (memory.store_bytes) {
			const view = stage(length, bytes);
			invoke(memory.store_bytes, ...pointer, view.byteOffset, length);
		} else {
			bytes.forEach((byte, i) => invoke(memory.store, ...pointer, i, byte));
		}
	}

	function wrap(of, values, loans, readOnly = false) {
		const t = types[of];
		if (t === "unit") return null;
		if (t === "boolean") return values[0] !== 0;
		if (isFloat(t)) return values[0];
		if (t.integer) {
			const [bits, signed] = t.integer;
			if (bits <= 32) return signed ? values[0] : values[0] >>> 0;
			const n = bits === 64 ? values[0] : BigInt.asUintN(64, values[0]) | (values[1] << 64n);
			return signed ? BigInt.asIntN(bits, n) : BigInt.asUintN(bits, n);
		}
		const token = Object.create(handlePrototype);
		Object.freeze(token);
		handles.set(token, { of, values, loans: borrowed.includes(of) ? loans : [], readOnly });
		return token;
	}

	function get(token) {
		const item = handles.get(token);
		if (!item) throw new TypeError("foreign or moved handle");
		if (item.loans.some((loan) => loan.ended)) throw new TypeError("expired borrow");
		return item;
	}

	function duplicate(token) {
		const item = get(token);
		if (!copyTypes.includes(item.of)) throw new TypeError("type is not Copy");
		return wrap(item.of, item.values, item.loans, item.readOnly);
	}

	function scalar(t, value) {
		// All float tags permit NaN. Wasm rounds number arguments to f32 at the call.
		if (isFloat(t)) {
			if (typeof value !== "number") throw new TypeError("invalid scalar");
			return [value];
		}
		if (!check(t, value)) return;
		if (t === "unit") return [];
		if (t === "boolean") return [Number(value)];
		return t.integer?.[0] === 128 ? [BigInt.asIntN(64, value), value >> 64n] : [value];
	}

	// Validate all uses before committing a move. No argument coercions or callbacks
	// between validation and the call, including for numbers and byte ranges.
	function inputs(overlap = false) {
		const uses = new Map();
		const loans = new Set();
		const ranges = overlap ? [] : null;
		const pointers = new Map();
		function take(of, value, access = "move") {
			const t = types[of];
			const plain = scalar(t, value);
			if (plain) return plain;
			const item = get(value);
			if (item.readOnly || item.of !== of) throw new TypeError("wrong handle type");
			const prior = uses.get(value);
			if (prior && (access !== "shared" || prior !== "shared")) throw new TypeError("overlapping object borrows");
			uses.set(value, access);
			for (const loan of item.loans) loans.add(loan);
			return item.values;
		}

		function argument({ of, lent, is_changed }, value) {
			const t = types[of];
			if (lent !== null) {
				const { at, end, length } = range(value);
				const stride = memories[lent]?.linear;
				if (!Number.isInteger(stride) || stride < 1) throw new TypeError("lent slice has no linear element size");
				if (at % stride !== 0) throw new RangeError("region offset is not aligned to element size");
				if (length % stride !== 0) throw new RangeError("region byte length is not a multiple of element size");
				if (ranges && length) {
					for (const prior of ranges) {
						if ((is_changed || prior.changed) && at < prior.end && prior.at < end) throw new TypeError("overlapping slice borrows");
					}
					ranges.push({ at, end, changed: is_changed });
				}
				if (t.text) decode(value.bytes);
				return [at, length / stride];
			}
			if (t.reference === undefined) return take(of, value);
			const memory = memories[t.reference];
			const values = take(memory.of, value, is_changed ? "unique" : "shared");
			if (pointers.has(value)) return pointers.get(value);
			const pointer = invoke(memory.new, 1);
			pointers.set(value, pointer);
			invoke(memory.store, ...pointer, 0, ...values);
			return pointer;
		}

		function commit() {
			for (const [token, access] of uses) {
				const item = get(token);
				if ((access !== "shared" || item.loan?.unique) && loans.has(item.loan)) throw new TypeError("object is also borrowed");
			}
			for (const [token, access] of uses) {
				const item = handles.get(token);
				if (item.loan && (access !== "shared" || item.loan.unique)) item.loan.ended = true;
				if (access === "move") handles.delete(token);
				else {
					if (!item.loan || item.loan.ended) item.loan = { ended: false, unique: access === "unique" };
					loans.add(item.loan);
				}
			}
			return [...loans];
		}
		return { argument, take, commit };
	}

	function call(path, ...args) {
		const fn = exports.get(path);
		if (!fn || args.length !== fn.parameters.length) throw new TypeError("unknown export or wrong arity");
		if (fn.scalars) {
			const given = fn.parameters.flatMap((p, i) => scalar(types[p.of], args[i]));
			return wrap(fn.result, invoke(fn.export, ...given), []);
		}
		const input = inputs(fn.overlap);
		const given = fn.parameters.map((p, i) => input.argument(p, args[i]));
		const loans = input.commit();
		const result = invoke(fn.export, ...given.flat());
		fn.parameters.forEach((p, i) => {
			const ref = types[p.of].reference;
			if (p.is_changed && ref !== undefined) handles.get(args[i]).values = invoke(memories[ref].load, ...given[i], 0);
		});
		return wrap(fn.result, result, loans);
	}

	function make(of, tag, ...fields) {
		if (!Number.isInteger(of) || opaque.includes(of)) throw new TypeError("opaque type");
		const t = types[of];
		const variant = t?.enum?.find((v) => v.name === tag) ?? (tag === "" && t?.struct);
		if (!variant || variant.members.length !== fields.length) throw new TypeError("wrong variant or arity");
		const input = inputs();
		const values = variant.members.flatMap((member, i) => input.take(member.of, fields[i]));
		return wrap(of, invoke(variant.make, ...values), input.commit());
	}

	// Destructuring consumes the parent, so there is never a second owner of a field.
	function split(token) {
		const item = get(token);
		const t = types[item.of];
		const variant = t.struct ?? t.enum?.[item.values[0]];
		if (!variant) throw new TypeError("no fields");
		handles.delete(token);
		if (item.loan) item.loan.ended = true;
		const readOnly = item.readOnly || opaque.includes(item.of);
		const fields = variant.members.map(({ of, get }) => wrap(of, invoke(get, ...item.values), item.loans, readOnly));
		return { tag: variant.name, fields };
	}

	function copyIn(of, source) {
		if (!Number.isInteger(of)) throw new TypeError("expected a type number");
		const t = types[of];
		const list = t.vec ?? t.string ?? t.slice ?? t.text;
		const memory = memories[list.memory];
		if (memory.linear !== null) throw new TypeError("use a region for a direct loan");
		if (isBytes(memory)) {
			const bytes = bytesOf(source);
			if (t.string || t.text) decode(bytes);
			const length = bytes.byteLength;
			const pointer = invoke(memory.new, length);
			storeBytes(memory, pointer, bytes);
			return wrap(of, invoke(list.make, ...pointer, BigInt(length)), []);
		}
		const items = Array.from(source);
		if (items.length > 0x7fff_ffff) throw new RangeError("array too long");
		const input = inputs();
		const pointer = invoke(memory.new, items.length);
		items.forEach((it, i) => invoke(memory.store, ...pointer, i, ...input.take(memory.of, it)));
		return wrap(of, invoke(list.make, ...pointer, BigInt(items.length)), input.commit());
	}

	function copyOut(token) {
		const item = get(token);
		const t = types[item.of];
		const list = t.vec ?? t.string ?? t.slice ?? t.text;
		const memory = memories[list.memory];
		const pointer = invoke(list.split, ...item.values);
		const length = Number(pointer.pop());
		if (length < 0 || length > 0x7fff_ffff) throw new RangeError("array too long");
		let result;
		if (isBytes(memory) && memory.load_bytes && length) {
			const view = stage(length);
			invoke(memory.load_bytes, ...pointer, view.byteOffset, length);
			result = view.slice();
		} else if (isBytes(memory)) {
			result = new Uint8Array(length);
			for (let i = 0; i < length; i++) result[i] = invoke(memory.load, ...pointer, i)[0];
		} else {
			result = Array.from({ length }, (_, i) => wrap(memory.of, invoke(memory.load, ...pointer, i), item.loans, item.readOnly || !!t.slice));
		}
		handles.delete(token);
		if (item.loan) item.loan.ended = true;
		return result;
	}

	function copyBytes(token) {
		const t = types[get(token).of];
		const list = t.vec ?? t.string ?? t.slice ?? t.text;
		if (!isBytes(memories[list?.memory])) throw new TypeError("no list of bytes");
		return copyOut(token);
	}

	// A returned &mut [u8] (e.g. StreamSlab::tail) lives in GC memory. No view
	// of it can escape to the caller and outlive the loan.
	function copyInto(token, source) {
		const bytes = bytesOf(source);
		const item = get(token);
		if (item.readOnly || !writable.includes(item.of)) throw new TypeError("not a mutable byte slice");
		const list = types[item.of].slice;
		const memory = memories[list.memory];
		const pointer = invoke(list.split, ...item.values);
		if (bytes.byteLength > pointer.pop()) throw new RangeError("too many bytes");
		storeBytes(memory, pointer, bytes);
	}

	const tree = bind(bindings, {
		of: (token) => get(token).of,
		call: (index, ...args) => call(functions[index].export, ...args),
		variants: (of) => types[of].enum ?? [types[of].struct],
		make,
		split,
		copyIn,
		copyOut,
		copyBytes,
	});
	return { ...api, call, make, split, duplicate, copyIn, copyOut, copyBytes, copyInto, ...tree };
}

// A fixed number of equal-sized reservations. Release only after the last consumer
// is done, including any pending stream write. No implicit wraparound or growth.
export class RegionPool {
	#slots = new Set();
	#free = [];

	constructor(api, length, count = 1) {
		if (!Number.isSafeInteger(count) || count < 1 || !Number.isSafeInteger(length) || length < 1)
			throw new RangeError("invalid region pool size");
		if (count * Math.ceil(length / 16) * 16 > 0xffff_fff0)
			throw new RangeError("region pool past 4 GiB");
		for (let i = 0; i < count; i++) {
			const slot = api.reserve(length);
			this.#slots.add(slot);
			this.#free.push(slot);
		}
	}

	acquire() {
		if (!this.#free.length) throw new RangeError("region pool exhausted");
		return this.#free.pop();
	}

	release(slot) {
		if (!this.#slots.has(slot) || this.#free.includes(slot)) throw new TypeError("region not checked out from this pool");
		this.#free.push(slot);
	}
}
