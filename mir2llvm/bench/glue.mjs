/** What `mir2llvm`'s modules lend from: more than any case has, as their allocator is what grows their memory. */
export const ROOM = 4 << 20;

/** Lends host bytes in a module's linear memory until the call ends. */
export class Lender {
	constructor({ memory, heap }) {
		this.memory = memory;
		this.next = this.start = heap.value >>> 0;
	}
	#take(count) {
		const at = this.next;
		const end = at + count;
		if (end > 0xffff_fff0) throw new RangeError(`${count} bytes at ${at} go past 4 GiB`);
		const next = ((end + 15) & ~15) >>> 0;
		const missing = next - this.memory.buffer.byteLength;
		if (missing > 0) this.memory.grow(Math.ceil(missing / 65536));
		this.next = next;
		return at;
	}
	lend(bytes) {
		const at = this.#take(bytes.byteLength);
		new Uint8Array(this.memory.buffer).set(bytes, at);
		return at;
	}
	end() { this.next = this.start; }
	reserve(count) {
		if (this.next !== this.start) throw new Error("bytes are still lent");
		const at = this.#take(count);
		this.start = this.next;
		return new Region(this.memory, at, count);
	}
}

class Region {
	constructor(memory, at, length) { this.memory = memory; this.at = at; this.length = length; }
	write(source, offset = 0) { new Uint8Array(this.memory.buffer, this.at + offset, source.byteLength).set(source); }
	readBytes() { return new Uint8Array(this.memory.buffer, this.at, this.length).slice(); }
	fill(run) { const result = run(new Uint8Array(this.memory.buffer, this.at, this.length)); if (typeof result?.then === "function") throw new TypeError("a region fill can't wait"); return result; }
}

/** The exports of a module of `mir2llvm`'s by their paths and by the last name of each, and what a `Lender` needs. */
export function named({ memory, allocate, ...exports }, room) {
	const at = allocate(room, 16);
	if (at === 0) throw new Error("no room");
	const paths = Object.entries(exports).filter(([path]) => path.includes("::"));
	return { ...exports, ...Object.fromEntries(paths.map(([path, it]) => [path.split("::").at(-1), it])), memory, allocate, heap: { value: at } };
}
