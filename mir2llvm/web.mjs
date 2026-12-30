// The binding over the linear memory of a module that `mir2llvm` made. Load the Wasm and the JSON of one trusted build with it.
//
// A value that JavaScript has no type for is a handle: a block of the module's memory that this alone knows the address of. A call or
// `make` that takes a handle by value consumes it, but for a slice, which it borrows. Any other stays until `dispose`, and nothing else
// frees it.
import { bind, check, decode } from "./shared.mjs";

// What `region` addresses, in one block that nothing else uses. `reserve` has no such limit.
const WINDOW = 1 << 20;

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

const isFloat = (t) => t === "single" || t === "double" || t === "maybe_single" || t === "maybe_double";
const isPlain = (t) => t === "unit" || t === "boolean" || isFloat(t) || t.integer !== undefined || t.array !== undefined;
// What a call takes and gives as it is. A number of 128 bits goes by its address, and so does an array.
const isDirect = (t) => isPlain(t) && t.integer?.[0] !== 128 && !t.array;

// The typed array whose elements are of this type.
function arrayOf(t) {
	if (isFloat(t)) return t.endsWith("single") ? Float32Array : Float64Array;
	const [bits, isSigned] = t.integer;
	switch (bits) {
		case 8: return isSigned ? Int8Array : Uint8Array;
		case 16: return isSigned ? Int16Array : Uint16Array;
		case 32: return isSigned ? Int32Array : Uint32Array;
		default: return isSigned ? BigInt64Array : BigUint64Array;
	}
}

// What kind of typed array a value is, which neither a subclass nor a prototype can change.
const kindOf = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(Uint8Array.prototype), Symbol.toStringTag).get;

export async function instantiate(wasm, json) {
	if (typeof json !== "string") throw new TypeError("expected index.json as text");
	const { schema, contract, functions, types, layouts, memories, bindings, arena: hasArena, ...marks } = JSON.parse(json);
	if (schema !== 1) throw new Error("unsupported index.json schema");
	const module = await WebAssembly.compile(wasm);
	const [section] = WebAssembly.Module.customSections(module, "snek.contract");
	if (!section || decode(new Uint8Array(section)) !== contract) throw new Error("index.wasm and index.json ABI contract mismatch");
	const { exports: own } = await WebAssembly.instantiate(module);
	const [opaque, isPrivate, copyTypes, borrowed, writable] =
		[marks.opaque, marks.private, marks.copy, marks.borrowed, marks.writable].map((it) => new Set(it));
	const exports = new Map(functions.map((it) => [it.export, it]));
	for (const it of functions) {
		it.isDirect = it.parameters.every(({ of }) => isDirect(types[of]));
		it.canBorrow = borrowed.has(it.result);
	}

	// ---- Memory

	let bytes = new Uint8Array(own.memory.buffer);
	let view = new DataView(own.memory.buffer);
	let trapped = false;
	// The arena that is open, if one is. Whatever is made has the one of its time.
	let arena = null;

	// Any call may grow the memory, and then every view of it is gone.
	function refresh() {
		if (bytes.buffer !== own.memory.buffer) {
			bytes = new Uint8Array(own.memory.buffer);
			view = new DataView(own.memory.buffer);
		}
	}

	function invoke(name, ...args) {
		if (trapped) throw new Error("instance trapped");
		try {
			return own[name](...args);
		} catch (error) {
			// The memory may be halfway through a change.
			trapped = true;
			throw error;
		} finally {
			refresh();
		}
	}

	// A block of no size is only its alignment, as in Rattle.
	function allocate(size, align) {
		if (size === 0) return align;
		if (size > 0x7fff_ffff) throw new RangeError("array too long");
		const at = invoke("allocate", size, align) >>> 0;
		if (at === 0) throw new RangeError("out of memory");
		return at;
	}

	function free(at, size, align) {
		if (size !== 0) invoke("deallocate", at, size, align);
	}

	/** A block for each of these layouts, or an error and none of them. */
	function allocateAll(needed) {
		const blocks = [];
		try {
			for (const { size, align } of needed) blocks.push(allocate(size, align));
		} catch (error) {
			if (!trapped) blocks.forEach((at, i) => free(at, needed[i].size, needed[i].align));
			throw error;
		}
		return blocks;
	}

	const isAlive = (item) => item.arena === null || item.arena === arena;

	// ---- Regions

	const ranges = new WeakMap();
	const temporary = new Set();
	let window = null;

	// The loans of a block's bytes, by where they are. Each region of the window is another token, which may have the bytes of others.
	const unlent = () => ({ readers: new Map(), writers: new Map() });
	const overlaps = (a, b) => Math.max(a.at, b.at) < Math.min(a.end, b.end);

	/** The loans that can't go on while a call has this region, and the map that has each. */
	function conflicts(item, isChanged) {
		const { readers, writers } = item.loans;
		const found = [];
		for (const lent of isChanged ? [readers, writers] : [writers]) {
			for (const [key, loan] of lent) if (overlaps(loan, item)) found.push({ lent, key, loan });
		}
		return found;
	}

	/** The loan of a region's bytes to a result. Those who read the same bytes share one. */
	function borrow({ at, end, length, loans }, unique) {
		const lent = unique ? loans.writers : loans.readers;
		// A region of the window has at most 2^20 bytes, and an address has 32 bits. One of `reserve` is alone in its block.
		const key = at * 2 ** 21 + Math.min(length, WINDOW);
		if (!lent.has(key)) lent.set(key, { ended: false, unique, at, end });
		return lent.get(key);
	}

	function region(at, length, more) {
		const item = { at, end: at + length, length, view: null, loans: unlent(), arena, ...more };
		const token = Object.freeze({
			at,
			length,
			get bytes() {
				range(token);
				// The caller can shadow `buffer` on the view, so this has it too.
				if (item.buffer !== own.memory.buffer) {
					item.buffer = own.memory.buffer;
					item.view = new Uint8Array(item.buffer, at, length);
				}
				return item.view;
			},
		});
		ranges.set(token, item);
		return token;
	}

	function range(token) {
		const item = ranges.get(token);
		if (!item) throw new TypeError("expected a region from this instance");
		if (!isAlive(item)) throw new TypeError("expired region");
		return item;
	}

	function checkLength(length) {
		if (!Number.isSafeInteger(length) || length < 0 || length > 0x7fff_ffff) throw new RangeError("invalid byte range");
	}

	/** Frees a region, and ends what still borrows from it. */
	function giveBack(token, item) {
		for (const lent of [item.loans.readers, item.loans.writers]) for (const loan of lent.values()) loan.ended = true;
		ranges.delete(token);
		free(item.at, item.length, 16);
	}

	const regions = {
		region(offset, length) {
			checkLength(offset);
			checkLength(length);
			if (offset + length > WINDOW) throw new RangeError(`byte range past ${WINDOW}, for which there is reserve()`);
			if (window === null || !isAlive(window)) window = { at: allocate(WINDOW, 16), loans: unlent(), arena };
			return region(window.at + offset, length, { loans: window.loans, arena: window.arena });
		},
		reserve(length) {
			checkLength(length);
			return region(allocate(length, 16), length, { isOwn: true });
		},
		release(token) {
			const item = range(token);
			if (!item.isOwn) throw new TypeError("not a region of reserve()");
			if (item.arena !== arena) throw new TypeError("a region from outside of the arena");
			giveBack(token, item);
		},
		copy(source) {
			if (!(source instanceof Uint8Array)) throw new TypeError("expected Uint8Array");
			const from = bytesOf(source);
			const token = region(allocate(from.byteLength, 16), from.byteLength);
			token.bytes.set(from);
			temporary.add(token);
			return token;
		},
		end() {
			for (const token of temporary) {
				const item = ranges.get(token);
				if (item.arena !== arena) continue;
				temporary.delete(token);
				giveBack(token, item);
			}
		},
	};

	// ---- Handles

	const handles = new WeakMap();
	const prototype = Object.freeze({
		[Symbol.dispose]() {
			const item = handles.get(this);
			if (!item) return;
			// Its memory went with its arena, or nobody can say what is in there.
			if (trapped || !isAlive(item)) {
				handles.delete(this);
				return;
			}
			if (item.arena !== arena) throw new TypeError("a handle from outside of the arena");
			ends(item);
			handles.delete(this);
			// What it borrowed may be gone, so its own code can't run any more.
			if (!item.readOnly && !item.loans.some((it) => it.ended)) drop(item.of, item.at, item.isOwn);
			free(item.at, layouts[item.of].size, layouts[item.of].align);
		},
	});

	/** A handle of the value at an address, whose block is the handle's from now on. */
	function handle(of, at, loans, more) {
		const token = Object.freeze(Object.create(prototype));
		// One that can only be looked into has parts that are still another's.
		const borrows = borrowed.has(of) || more?.readOnly;
		handles.set(token, { of, at, loans: borrows ? loans : [], readOnly: false, isOwn: false, loan: null, arena, ...more });
		return token;
	}

	function get(token) {
		const item = handles.get(token);
		if (!item) throw new TypeError("foreign or moved handle");
		if (!isAlive(item)) throw new TypeError("expired arena");
		if (item.arena !== arena) throw new TypeError("a handle from outside of the arena");
		if (item.loans.some((it) => it.ended)) throw new TypeError("expired borrow");
		return item;
	}

	function ends(item) {
		if (item.loan) item.loan.ended = true;
	}

	function consume(token, item) {
		ends(item);
		handles.delete(token);
	}

	function freeBlock({ of, at }) {
		free(at, layouts[of].size, layouts[of].align);
	}

	function variantAt(of, at) {
		const t = types[of];
		if (t.struct) return t.struct;
		const { tag: place, untagged } = layouts[of];
		if (!place) return t.enum[untagged ?? 0];
		const [offset, size] = place;
		const from = at + offset;
		const tag = size === 1 ? view.getInt8(from) : size === 2 ? view.getInt16(from, true) :
			size === 4 ? view.getInt32(from, true) : Number(view.getBigInt64(from, true));
		const found = t.enum.find((it) => it.tag === tag) ?? t.enum[untagged];
		if (!found) throw new Error("no variant has this tag");
		return found;
	}

	// The name of a kind is a string, which has a `slice` itself.
	const listOf = (t) => typeof t === "object" ? t.vec ?? t.string ?? t.slice ?? t.text : undefined;

	function partsOf(of, at) {
		const { list } = layouts[of];
		const element = memories[listOf(types[of]).memory];
		const read = (index) => view.getUint32(at + list[index], true);
		const pointer = read(0);
		const length = read(list.length - 1);
		// A slice of the caller's has just as many as it has room for.
		return { element: element.of, stride: element.linear ?? 0, pointer, length, capacity: list.length === 3 ? read(1) : length };
	}

	function freeElements({ element, stride, pointer, capacity }) {
		free(pointer, stride * capacity, layouts[element].align);
	}

	/** Drops the value at an address, and leaves the block that it is in. A slice only has elements to drop if they are this binding's. */
	function drop(of, at, isOwn) {
		const layout = layouts[of];
		if (layout.drop) {
			invoke(layout.drop, at);
			return;
		}
		if (!layout.owns && !isOwn) return;
		const t = types[of];
		if (listOf(t)) {
			const parts = partsOf(of, at);
			if (layouts[parts.element].owns) {
				for (let i = 0; i < parts.length; i++) drop(parts.element, parts.pointer + i * parts.stride);
			}
			freeElements(parts);
		} else if (t.struct || t.enum) {
			for (const it of variantAt(of, at).members) drop(it.of, at + it.at);
		}
	}

	// ---- Values

	/** A copy of a typed array, which nobody else changes and which stays when the memory grows. */
	function snapshot({ of: element, len }, value) {
		const t = types[element];
		const Kind = arrayOf(t);
		if (kindOf.call(value) !== Kind.name) throw new TypeError(`expected ${Kind.name}`);
		const own = new Kind(value);
		if (own.length !== len) throw new RangeError(`expected ${len} elements, not ${own.length}`);
		if (isFloat(t)) own.forEach((it) => check(t, it));
		return own;
	}

	/** What `writePlain` or a call takes for a number, a `bool`, an array or a unit, which has no argument. */
	function plain(of, value) {
		const t = types[of];
		if (t.array) return snapshot(t.array, value);
		check(t, value);
		if (t === "boolean") return Number(value);
		if (!layouts[of].word) return value;
		if (value > 0xffff_ffffn && !t.integer[1] || t.integer[1] && BigInt.asIntN(32, value) !== value)
			throw new RangeError("a usize or isize past 32 bits");
		return Number(value);
	}

	function shown(of, value) {
		const t = types[of];
		if (t === "unit") return null;
		if (t === "boolean") return value !== 0;
		if (isFloat(t)) return value;
		const [bits, isSigned] = t.integer;
		if (layouts[of].word) return BigInt(isSigned ? value : value >>> 0);
		if (bits === 64) return isSigned ? value : BigInt.asUintN(64, value);
		return isSigned ? value : value >>> 0;
	}

	function readPlain(of, at) {
		const t = types[of];
		if (t === "unit") return null;
		if (t === "boolean") return view.getUint8(at) !== 0;
		if (isFloat(t)) return t.endsWith("single") ? view.getFloat32(at, true) : view.getFloat64(at, true);
		if (t.array) {
			const { of: element, len } = t.array;
			if (isBytes(element)) return bytes.slice(at, at + len);
			const { size } = layouts[element];
			return arrayOf(types[element]).from({ length: len }, (_, i) => readPlain(element, at + i * size));
		}
		const [bits, isSigned] = t.integer;
		if (layouts[of].word) return BigInt(isSigned ? view.getInt32(at, true) : view.getUint32(at, true));
		switch (bits) {
			case 8: return isSigned ? view.getInt8(at) : view.getUint8(at);
			case 16: return isSigned ? view.getInt16(at, true) : view.getUint16(at, true);
			case 32: return isSigned ? view.getInt32(at, true) : view.getUint32(at, true);
			case 64: return isSigned ? view.getBigInt64(at, true) : view.getBigUint64(at, true);
			default: {
				const high = isSigned ? view.getBigInt64(at + 8, true) : view.getBigUint64(at + 8, true);
				return high << 64n | view.getBigUint64(at, true);
			}
		}
	}

	/** Puts what `plain` gave at an address. */
	function writePlain(of, at, it) {
		const t = types[of];
		if (t === "unit") return;
		if (t.array) {
			const { of: element } = t.array;
			if (isBytes(element)) bytes.set(it, at);
			else it.forEach((each, i) => writePlain(element, at + i * layouts[element].size, each));
			return;
		}
		if (t === "boolean") view.setUint8(at, it);
		else if (isFloat(t)) t.endsWith("single") ? view.setFloat32(at, it, true) : view.setFloat64(at, it, true);
		else if (layouts[of].word) view.setInt32(at, it, true);
		else {
			switch (t.integer[0]) {
				case 8: view.setInt8(at, it); break;
				case 16: view.setInt16(at, it, true); break;
				case 32: view.setInt32(at, it, true); break;
				case 64: view.setBigInt64(at, it, true); break;
				default:
					view.setBigUint64(at, BigInt.asUintN(64, it), true);
					view.setBigInt64(at + 8, BigInt.asIntN(64, it >> 64n), true);
			}
		}
	}

	/** What is at these addresses: each number as it is, and else a handle of its own with the same bytes. Without memory it takes none. */
	function take(parts, loans, more) {
		const blocks = allocateAll(parts.filter(({ of }) => !isPlain(types[of])).map(({ of }) => layouts[of]));
		let next = 0;
		return parts.map(({ of, at }) => {
			if (isPlain(types[of])) return readPlain(of, at);
			const to = blocks[next++];
			bytes.copyWithin(to, at, at + layouts[of].size);
			return handle(of, to, loans, more);
		});
	}

	// Everything is checked before anything moves. Nothing of the caller's runs between.
	function inputs() {
		const uses = new Map();
		const loans = new Set();
		const regions = [];

		function use(of, value, access) {
			const item = get(value);
			if (item.of !== of || item.readOnly) throw new TypeError("wrong handle type");
			const prior = uses.get(value);
			if (prior && (access !== "shared" || prior.access !== "shared")) throw new TypeError("overlapping object borrows");
			uses.set(value, { item, access });
			item.loans.forEach((it) => loans.add(it));
			return item;
		}

		/** Checks a value that moves, and gives what puts it at an address. */
		function move(of, value) {
			if (isPlain(types[of])) {
				const it = plain(of, value);
				return (to) => writePlain(of, to, it);
			}
			// The elements of a slice stay with its handle, so that what has the slice now only borrows it.
			const isSlice = types[of].slice || types[of].text;
			const item = use(of, value, !isSlice ? "move" : writable.has(of) ? "unique" : "shared");
			if (isSlice) return (to) => bytes.copyWithin(to, item.at, item.at + layouts[of].size);
			return (to) => {
				bytes.copyWithin(to, item.at, item.at + layouts[of].size);
				freeBlock(item);
			};
		}

		function lend(token, { lent, of, is_changed }, canBorrow) {
			const item = range(token);
			const { at, length } = item;
			const stride = memories[lent].linear;
			if (at % stride !== 0) throw new RangeError("region offset is not aligned to element size");
			if (length % stride !== 0) throw new RangeError("region byte length is not a multiple of element size");
			for (const prior of regions) {
				if ((is_changed || prior.is_changed) && overlaps(prior.item, item)) throw new TypeError("overlapping slice borrows");
			}
			if (types[of].text) decode(token.bytes);
			regions.push({ item, is_changed, canBorrow, stale: conflicts(item, is_changed) });
			return [at, length / stride];
		}

		/** Takes what the call uses, and allocates these layouts for it. An error leaves each handle and region as it was. */
		function commit(needed) {
			for (const { item, access } of uses.values()) {
				if ((access !== "shared" || item.loan?.unique) && loans.has(item.loan)) throw new TypeError("object is also borrowed");
			}
			for (const { stale } of regions) {
				if (stale.some(({ loan }) => loans.has(loan))) throw new TypeError("object is also borrowed");
			}
			const blocks = allocateAll(needed);
			for (const [token, { item, access }] of uses) {
				if (item.loan && (access !== "shared" || item.loan.unique)) item.loan.ended = true;
				if (access === "move") handles.delete(token);
				else {
					if (!item.loan || item.loan.ended) item.loan = { ended: false, unique: access === "unique" };
					loans.add(item.loan);
				}
			}
			for (const { item, is_changed, canBorrow, stale } of regions) {
				for (const { lent, key, loan } of stale) {
					loan.ended = true;
					lent.delete(key);
				}
				if (canBorrow) loans.add(borrow(item, is_changed));
			}
			return { loans: [...loans], blocks };
		}
		return { use, move, lend, commit };
	}

	// ---- Operations

	function call(path, ...args) {
		const fn = exports.get(path);
		if (!fn || args.length !== fn.parameters.length) throw new TypeError("unknown export or wrong arity");
		const { result } = fn;
		// Where a result goes that isn't a number.
		const returned = isDirect(types[result]) ? [] : [layouts[result]];
		const given = [];
		const blocks = [];
		let loans = [];
		let to;
		if (fn.isDirect) {
			fn.parameters.forEach(({ of }, i) => {
				const it = plain(of, args[i]);
				// A unit has no size, so its address may be any.
				given.push(it === null ? 1 : it);
			});
			[to] = allocateAll(returned);
		} else {
			const input = inputs();
			const numbers = [];
			const number = (of, value) => {
				numbers.push([given.push(0) - 1, of, plain(of, value)]);
			};
			fn.parameters.forEach((parameter, i) => {
				const { of, lent, is_changed } = parameter;
				const reference = types[of].reference;
				if (lent !== null) given.push(...input.lend(args[i], parameter, fn.canBorrow));
				else if (reference !== undefined) {
					const target = memories[reference].of;
					if (isPlain(types[target])) number(target, args[i]);
					else given.push(input.use(target, args[i], is_changed ? "unique" : "shared").at);
				} else if (isDirect(types[of])) given.push(plain(of, args[i]) ?? 1);
				else if (isPlain(types[of])) number(of, args[i]);
				// The caller keeps the elements of a slice.
				else if (types[of].slice) given.push(input.use(of, args[i], "shared").at);
				else {
					const item = input.use(of, args[i], "move");
					blocks.push(item);
					given.push(item.at);
				}
			});
			const made = input.commit([...returned, ...numbers.map(([, of]) => layouts[of])]);
			loans = made.loans;
			if (returned.length) to = made.blocks.shift();
			numbers.forEach(([index, of, value], i) => {
				const at = made.blocks[i];
				writePlain(of, at, value);
				blocks.push({ of, at });
				given[index] = at;
			});
		}
		if (to === undefined) {
			const value = invoke(path, ...given);
			blocks.forEach(freeBlock);
			return shown(result, value);
		}
		invoke(path, to, ...given);
		blocks.forEach(freeBlock);
		if (!isPlain(types[result])) return handle(result, to, loans);
		const value = readPlain(result, to);
		freeBlock({ of: result, at: to });
		return value;
	}

	function make(of, tag, ...fields) {
		if (!Number.isInteger(of) || opaque.has(of)) throw new TypeError("opaque type");
		const t = types[of];
		const variant = t?.enum?.find((it) => it.name === tag) ?? (tag === "" && t?.struct);
		if (!variant || variant.members.length !== fields.length) throw new TypeError("wrong variant or arity");
		const input = inputs();
		const moves = variant.members.map((it, i) => input.move(it.of, fields[i]));
		const { tag: place } = layouts[of];
		const { loans, blocks: [at] } = input.commit([layouts[of]]);
		moves.forEach((it, i) => it(at + variant.members[i].at));
		if (place && variant.tag !== undefined) {
			const [offset, size] = place;
			if (size === 8) view.setBigInt64(at + offset, BigInt(variant.tag), true);
			else if (size === 4) view.setInt32(at + offset, variant.tag, true);
			else if (size === 2) view.setInt16(at + offset, variant.tag, true);
			else view.setInt8(at + offset, variant.tag);
		}
		return handle(of, at, loans);
	}

	/** Takes a value apart, whose parts then have no other owner. */
	function split(token) {
		const item = get(token);
		if (isPrivate.has(item.of)) throw new TypeError("only its crate takes this type apart");
		const t = types[item.of];
		if (!t.struct && !t.enum) throw new TypeError("no fields");
		const { name, members } = variantAt(item.of, item.at);
		const parts = members.map(({ of, at }) => ({ of, at: item.at + at }));
		const fields = take(parts, item.loans, { readOnly: item.readOnly });
		consume(token, item);
		freeBlock(item);
		return { tag: name, fields };
	}

	const isBytes = (of) => types[of].integer?.[0] === 8 && !types[of].integer[1];
	const byte = { integer: [8, false] };

	function bytesOf(source) {
		if (!(source instanceof Uint8Array)) return Uint8Array.from(source, (it) => check(byte, it) && it);
		// A subclass can run code of the caller's, and another thread can write to shared memory.
		const plain = new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
		return plain.buffer instanceof ArrayBuffer && plain.buffer !== own.memory.buffer ? plain : plain.slice();
	}

	/** A list with these elements, or a slice of them that lasts until it is disposed of. */
	function copyIn(of, source) {
		const t = types[of];
		const list = listOf(t);
		if (!list || opaque.has(of)) throw new TypeError("expected the number of a list's type");
		const { of: element, linear } = memories[list.memory];
		const stride = linear ?? 0;
		const needed = (count) => [{ size: count * stride, align: layouts[element].align }, layouts[of]];
		let count, fill, made;
		if (isBytes(element)) {
			const from = bytesOf(source);
			if (t.string || t.text) decode(from);
			count = from.byteLength;
			made = { loans: [], blocks: allocateAll(needed(count)) };
			fill = (to) => bytes.set(from, to);
		} else {
			const items = Array.from(source);
			const input = inputs();
			const moves = items.map((it) => input.move(element, it));
			count = items.length;
			made = input.commit(needed(count));
			fill = (to) => moves.forEach((it, i) => it(to + i * stride));
		}
		const [pointer, at] = made.blocks;
		const offsets = layouts[of].list;
		fill(pointer);
		view.setUint32(at + offsets[0], pointer, true);
		for (const offset of offsets.slice(1)) view.setUint32(at + offset, count, true);
		return handle(of, at, made.loans, { isOwn: offsets.length === 2 });
	}

	function bytesIn(token) {
		const item = get(token);
		const list = listOf(types[item.of]);
		if (!list || !isBytes(memories[list.memory].of)) throw new TypeError("no list of bytes");
		const { pointer, length } = partsOf(item.of, item.at);
		return bytes.subarray(pointer, pointer + length);
	}

	/** Takes a list apart. The elements of a slice stay its owner's, so one of those can only be looked into. */
	function copyOut(token) {
		const item = get(token);
		if (!listOf(types[item.of])) throw new TypeError("no list");
		const parts = partsOf(item.of, item.at);
		const isOwn = !item.readOnly && (item.isOwn || !types[item.of].slice && !types[item.of].text);
		let result;
		if (isBytes(parts.element)) result = bytesIn(token).slice();
		else {
			const all = Array.from({ length: parts.length }, (_, i) => ({ of: parts.element, at: parts.pointer + i * parts.stride }));
			result = take(all, item.loans, { readOnly: !isOwn });
		}
		consume(token, item);
		if (isOwn) freeElements(parts);
		freeBlock(item);
		return result;
	}

	function copyBytes(token) {
		bytesIn(token);
		return copyOut(token);
	}

	function copyInto(token, source) {
		const from = bytesOf(source);
		const item = get(token);
		if (item.readOnly || !writable.has(item.of)) throw new TypeError("not a mutable byte slice");
		const to = bytesIn(token);
		if (from.byteLength > to.byteLength) throw new RangeError("too many bytes");
		to.set(from);
	}

	function duplicate(token) {
		const item = get(token);
		if (!copyTypes.has(item.of)) throw new TypeError("type is not Copy");
		return take([item], item.loans, { readOnly: item.readOnly })[0];
	}

	function inArena(run) {
		if (!hasArena) throw new TypeError("a static of this package may keep what an arena frees");
		if (arena) throw new TypeError("an arena within an arena");
		if (!invoke("arena_start")) throw new RangeError("out of memory");
		arena = {};
		try {
			const result = run();
			if (typeof result?.then === "function") throw new TypeError("an arena ends with the call, and can't wait");
			return result;
		} finally {
			for (const token of temporary) if (ranges.get(token).arena === arena) temporary.delete(token);
			arena = null;
			if (!trapped) invoke("arena_end");
		}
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
	return { ...regions, call, make, split, duplicate, copyIn, copyOut, copyBytes, copyInto, view: bytesIn, arena: inArena, ...tree };
}

// A fixed number of equal-sized reservations. Release one only after the last consumer is done, including any pending stream write.
export class RegionPool {
	#slots = new Set();
	#free = [];

	constructor(api, length, count = 1) {
		if (!Number.isSafeInteger(count) || count < 1 || !Number.isSafeInteger(length) || length < 1)
			throw new RangeError("invalid region pool size");
		if (count * Math.ceil(length / 16) * 16 > 0xffff_fff0) throw new RangeError("region pool past 4 GiB");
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
