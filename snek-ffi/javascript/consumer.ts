// One program over the packages that `snek js` and `snek ffi` write for the same crate: only what `slab` resolves to differs.
import { type Api, type U53, type U64, load } from "slab";

function ok(held: boolean, what: string): asserts held {
	if (!held) throw new Error(what);
}

function cache(api: Api) {
	const { Cache } = api.slab;
	using cache = Cache.new(64, 4, 1000n);
	const opened = api.types.Option_slab_cache_TrackId.split(Cache.open(cache));
	ok(opened.tag === "Some", "a track");
	using track = opened.fields._0;
	const begun = api.types.Option_slab_arena_GroupId.split(Cache.begin(cache, api.duplicate(track)));
	ok(begun.tag === "Some", "a group");
	using group = begun.fields._0;
	ok(Cache.push(cache, api.duplicate(group), api.copy(new Uint8Array([1, 2, 3]))), "a frame");
	const chunk = api.types.Option_Slice_u8.split(Cache.chunk(cache, api.duplicate(group), 0));
	ok(chunk.tag === "Some", "a chunk");
	const items: Uint8Array = api.types.Slice_u8.split(chunk.fields._0);
	ok(items instanceof Uint8Array && items.join() === "1,2,3", "its bytes");
	const used: U64 = Cache.used(cache);
	ok(used > 0n, "what it uses");
	api.end();
	return used;
}

function store(api: Api) {
	const { StreamSlab, SliceRef } = api.slab;
	using store = StreamSlab.new(16, 2);
	const all = api.copy(new Uint8Array([9, 8, 7]));
	const added = api.types.Option_slab_store_SliceRef.split(StreamSlab.append(store, all));
	api.end();
	ok(added.tag === "Some", "a piece");
	const piece = added.fields._0;
	const len: U53 = SliceRef.len(piece);
	ok(len === 3, "its length");
	const lent = api.types.Option_Slice_u8.split(StreamSlab.get(store, piece));
	ok(lent.tag === "Some", "what it has");
	const copied: Uint8Array = api.types.Slice_u8.bytes(lent.fields._0);
	ok(copied.length === 3 && copied[0] === 9, "a copy");
	StreamSlab.release(store, piece);
}

export async function run(): Promise<string> {
	const api: Api = await load();
	store(api);
	return String(cache(api));
}

// Each of these has to fail to compile, whichever package it is.
export function wrong(api: Api) {
	const { Cache, StreamSlab } = api.slab;
	// @ts-expect-error a `u64` is a `bigint`
	Cache.new(64, 4, 1000);
	// @ts-expect-error and a `u32` is none
	Cache.new(64n, 4, 1000n);
	const store = StreamSlab.new(16, 2);
	// @ts-expect-error of another type
	Cache.used(store);
	// @ts-expect-error bytes cross only by a region that says whether they are copied
	StreamSlab.append(store, new Uint8Array(1));
	// @ts-expect-error a `u64` isn't known to fit a `number`
	const allocated: U53 = StreamSlab.allocated(store);
	return allocated;
}
