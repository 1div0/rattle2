// What the binding itself does: who frees what and when, regions, arenas, and what it refuses.

function assert(ok, message) {
	if (!ok) throw new Error(message);
}

function refuses(Kind, run, why) {
	try {
		run();
	} catch (error) {
		assert(error instanceof Kind && error.message.includes(why), `${error?.stack} instead of ${why}`);
		return;
	}
	throw new Error(`accepted what is "${why}"`);
}

/** An instance, and how many blocks its allocator has out. */
export async function started(folder, json, host) {
	const { instantiate } = await host.load(folder + "/index.mjs");
	const wasm = await host.bytes(folder + "/index.wasm");
	const plain = WebAssembly.instantiate;
	let own;
	WebAssembly.instantiate = async (...given) => {
		const instance = await plain.apply(WebAssembly, given);
		own = instance.exports;
		return instance;
	};
	try {
		return { api: await instantiate(wasm, json), live: () => own.live(), memory: () => own.memory.buffer };
	} finally {
		WebAssembly.instantiate = plain;
	}
}

const encode = (text) => new TextEncoder().encode(text);

function disposal({ api, live, memory }) {
	const { String: text, str, Vec_String: Strings, Vec_u8: Bytes, Option_str: Maybe, Option_u64: Time } = api.types;
	const { Claims, Lease, Reason, Closed } = api.moq_auth;
	const none = () => Time.make("None", {});
	const before = live();
	const make = () => Claims.make({ root: text.make("demo"), publish: Strings.make(["a", "b/c"].map(text.make)), subscribe: Strings.make([]) });

	const claims = make();
	assert(live() > before, "a value has memory");
	claims[Symbol.dispose]();
	claims[Symbol.dispose]();
	assert(live() === before, "disposing of a value frees all of it");
	refuses(TypeError, () => Claims.validate(claims), "moved handle");
	// A call that takes a value drops it.
	const taken = make();
	assert(api.split(Claims.validate(taken)).tag === "Ok" && live() === before, "a call frees what it takes");
	refuses(TypeError, () => Claims.validate(taken), "moved handle");

	// Each part of one that is taken apart has another owner.
	const { fields } = Claims.split(make());
	refuses(TypeError, () => Claims.make({ ...fields, root: fields.publish }), "wrong handle type");
	const joined = Claims.make(fields);
	assert(text.split(Claims.split(joined).fields.root) === "demo", "a part keeps its value");
	fields.publish[Symbol.dispose]();
	assert(live() > before, "the last parts still have memory");

	// A slice stays with who made it, and ends what has borrowed it.
	const start = live();
	const lease = Lease.new(none(), none(), 0n, 1n);
	const detail = str.make("quota");
	const closed = Lease.refuse(lease, Reason.make("Forbidden", {}), Maybe.make("Some", { _0: detail }));
	const { detail: shown, reason } = Closed.split(closed).fields;
	assert(text.split(api.split(shown).fields[0]) === "quota", "the text of a slice");
	reason[Symbol.dispose]();
	const borrower = Maybe.make("Some", { _0: detail });
	detail[Symbol.dispose]();
	refuses(TypeError, () => Maybe.split(borrower), "expired borrow");
	borrower[Symbol.dispose]();
	lease[Symbol.dispose]();
	assert(live() === start, "a slice's elements are freed once");

	// A view has the bytes themselves.
	const bytes = Bytes.make(Uint8Array.of(1, 2, 3));
	const view = api.view(bytes);
	assert(view.buffer === memory() && String(view) === "1,2,3", "a view is the module's memory");
	assert(String(Bytes.split(bytes)) === "1,2,3" && live() === start, "a copy is JavaScript's own");
	const strings = Strings.make([]);
	refuses(TypeError, () => api.view(strings), "no list of bytes");
	strings[Symbol.dispose]();
	refuses(TypeError, () => text.make(1), "expected a string");
}

function regions({ api, live, memory }, RegionPool) {
	const { check_detail } = api.moq_auth;
	api.region(0, 0);
	const before = live();
	const first = api.region(16, 4);
	first.bytes.set([1, 2, 3, 4]);
	assert(api.region(18, 2).bytes[0] === 3 && first.at % 16 === 0, "regions of one window share its bytes");
	refuses(RangeError, () => api.region(1 << 20, 1), "reserve()");
	for (const [offset, length] of [[-1, 1], [0, -1], [0.5, 1], [0, NaN]]) refuses(RangeError, () => api.region(offset, length), "invalid byte range");
	refuses(RangeError, () => api.reserve(2 ** 32), "invalid byte range");

	const own = api.reserve(3);
	own.bytes.set([7, 8, 9]);
	const view = own.bytes;
	assert(own.bytes === view, "one view until the memory grows");
	const large = api.reserve(memory().byteLength);
	assert(view.byteLength === 0 && String(own.bytes) === "7,8,9", "a region outlives its view");
	api.release(large);
	api.release(own);
	refuses(TypeError, () => own.bytes, "region from this instance");
	refuses(TypeError, () => api.release(own), "region from this instance");
	refuses(TypeError, () => api.release(first), "not a region of reserve()");

	// `copy` takes what is the module's own memory too, and `end` frees what it made.
	const copied = api.copy(first.bytes);
	assert(String(copied.bytes) === "1,2,3,4" && copied.at !== first.at, "a copy");
	api.end();
	refuses(TypeError, () => copied.bytes, "region from this instance");
	assert(live() === before, "regions are back");

	const wrong = api.copy(Uint8Array.of(0xc0, 0x80));
	refuses(TypeError, () => check_detail(wrong), "");
	refuses(TypeError, () => check_detail({ at: 0, length: 4 }), "region from this instance");
	api.end();

	const pool = new RegionPool(api, 1200, 2);
	const slots = [pool.acquire(), pool.acquire()];
	refuses(RangeError, () => pool.acquire(), "exhausted");
	pool.release(slots[0]);
	refuses(TypeError, () => pool.release(slots[0]), "not checked out");
	assert(pool.acquire() === slots[0], "a pool gives the same region again");
	slots.forEach(api.release);
	assert(live() === before, "a pool's regions are back");
}

function arenas({ api, live, memory }) {
	const { String: text, Vec_String: Strings } = api.types;
	const { Claims } = api.moq_auth;
	api.region(0, 0);
	const input = api.reserve(16);
	const outside = text.make("outside");
	const before = live();
	const request = (path) => {
		input.bytes.set(encode(path));
		const copied = api.copy(encode("demo"));
		assert(copied.length === 4, "a copy in an arena");
		const claims = Claims.make({ root: text.make("demo"), publish: Strings.make([text.make("a")]), subscribe: Strings.make([]) });
		const { tag } = api.split(Claims.validate(claims));
		return { tag, left: text.make("left"), copied };
	};
	const seen = api.arena(() => request("a"));
	assert(seen.tag === "Ok", "an arena gives what is JavaScript's");
	refuses(TypeError, () => text.split(seen.left), "expired arena");
	refuses(TypeError, () => seen.copied.bytes, "expired region");
	seen.left[Symbol.dispose]();
	assert(live() === before, "an arena frees what it left");
	const size = memory().byteLength;
	for (let i = 0; i < 5000; i++) api.arena(() => request("b"));
	assert(memory().byteLength === size && live() === before, "requests in arenas take no more memory");

	// What is from outside of it can't get in, as it could keep something of the arena's.
	refuses(TypeError, () => api.arena(() => text.split(outside)), "outside of the arena");
	refuses(TypeError, () => api.arena(() => outside[Symbol.dispose]()), "outside of the arena");
	refuses(TypeError, () => api.arena(() => api.release(input)), "outside of the arena");
	refuses(TypeError, () => api.arena(() => api.arena(() => 0)), "an arena within an arena");
	refuses(TypeError, () => api.arena(async () => 0), "can't wait");
	refuses(RangeError, () => api.arena(() => api.reserve(-1)), "invalid byte range");
	assert(live() === before && String(input.bytes.slice(0, 1)) === "98", "an arena ends when what it runs throws");
	const kept = api.copy(encode("kept"));
	api.arena(() => api.end());
	assert(kept.bytes[0] === 107, "an arena leaves the copies from before");
	api.end();
	assert(text.split(outside) === "outside", "a handle from before is whole");
	api.release(input);
}

export async function binding({ folder }, host) {
	const json = await host.text(folder + "/index.json");
	const { bindings } = JSON.parse(json);
	const { RegionPool, load } = await host.load(folder + "/index.mjs");
	const start = () => started(folder, json, host);
	disposal(await start());
	regions(await start(), RegionPool);
	arenas(await start());

	// `load` finds the files that are beside it.
	const api = await load();
	const names = [];
	for (const [name, written] of [["Option_u64", "Option<u64>"], ["Vec_String", "Vec<String>"]]) names[bindings.types[name].make[1]] = written;
	const { exercise } = await host.load(folder + "/consumer.mjs");
	exercise(api, names);
	const { request } = await host.load(folder + "/own.mjs");
	assert(request(api, encode("demo")) === "demo", "a request in an arena");
	return true;
}

/** What borrows from memory that is freed can't be read after, nor what was taken out of it. */
export async function borrows({ folder }, host) {
	const json = await host.text(folder + "/index.json");
	const { api, live } = await started(folder, json, host);
	const description = JSON.parse(json);
	const numbered = (name) => description.types.findIndex(name);
	const bytes = numbered((it) => it.vec);
	const set = numbered((it) => it.struct);
	const sets = numbered((it) => it.slice && description.memories[it.slice.memory].of === set);
	assert(bytes >= 0 && set >= 0 && sets >= 0, "a description with each type");

	const copied = api.t.same(api.copy(Uint8Array.of(1, 2, 3)));
	assert(String(api.view(copied)) === "1,2,3", "a borrow of a region");
	api.end();
	refuses(TypeError, () => api.view(copied), "expired borrow");
	refuses(TypeError, () => api.copyOut(copied), "expired borrow");
	copied[Symbol.dispose]();
	const region = api.reserve(3);
	const lent = api.t.same(region);
	const other = api.reserve(3);
	api.release(other);
	assert(api.copyOut(lent).length === 3, "another region's end is none of its own");
	const last = api.t.same(region);
	api.release(region);
	refuses(TypeError, () => api.view(last), "expired borrow");
	last[Symbol.dispose]();
	assert(live() === 0, "nothing of a region is left");

	const made = () => api.copyIn(sets, [api.make(set, "", api.copyIn(bytes, [7, 8, 9]))]);
	const owner = made();
	const [first] = api.copyOut(api.t.all(owner));
	const [field] = api.split(first).fields;
	assert(String(api.view(field)) === "7,8,9", "what a borrowed value has");
	const [second] = api.copyOut(api.t.all(owner));
	owner[Symbol.dispose]();
	refuses(TypeError, () => api.view(field), "expired borrow");
	refuses(TypeError, () => api.split(second), "expired borrow");
	for (const it of [field, second]) it[Symbol.dispose]();
	assert(live() === 0, "nothing of a slice is left");
	return true;
}

/** After a trap nothing says what is in the memory, so the instance does nothing any more. */
export async function trapped({ folder }, host) {
	const json = await host.text(folder + "/index.json");
	const { api, live } = await started(folder, json, host);
	const { ops } = api;
	assert(ops.add_i128(-5n, 3n) === -2n && ops.sub_u128((1n << 128n) - 1n, 1n) === (1n << 128n) - 2n, "numbers of 128 bits");
	assert(ops.neg_isize(5n) === -5n && ops.cast_u32_usize(0xffff_ffff) === 0xffff_ffffn, "a usize is a bigint");
	refuses(RangeError, () => ops.add_usize(1n << 32n, 0n), "past 32 bits");
	refuses(RangeError, () => ops.add_isize(-(1n << 31n) - 1n, 0n), "past 32 bits");
	refuses(RangeError, () => ops.add_u8(256, 0), "out of range");
	assert(live() === 0, "numbers leave nothing");
	refuses(WebAssembly.RuntimeError, () => ops.add_u8(255, 1), "");
	refuses(Error, () => ops.add_u8(1, 1), "instance trapped");
	return true;
}
