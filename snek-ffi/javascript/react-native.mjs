// What test.sh bundles for Hermes: the suite over the packages for React Native, and calls on another thread. host.cpp runs it, or an app
// of React Native's that app.sh makes.
import { TurboModuleRegistry } from "react-native";
import { utf8 } from "slab/engine.js";
import * as slab from "slab";
import * as moq_wire from "moq_wire";
import * as kept from "kept";
import slabTable from "slab/index.json";
import wireTable from "moq_wire/index.json";
import keptTable from "kept/index.json";
import cases from "./cases.json";
import * as consumer from "./consumer.mjs";
import { suite } from "./suite.mjs";

// Only the tests decode text by it.
globalThis.TextDecoder ??= class {
	decode(bytes) {
		return utf8.decode(bytes);
	}
};

// `read` gives the text of one of a crate's files. `elsewhere` calls a function on another thread, which only host.cpp can.
export async function run({ read, collect, elsewhere, only }) {
	const raw = { slab: {}, kept: {} };
	TurboModuleRegistry.getEnforcing("SnekSlab").install(raw.slab);
	TurboModuleRegistry.getEnforcing("SnekKept").install(raw.kept);
	const packages = {
		slab: { load: slab.load, table: slabTable, cases: cases.slab },
		moq_wire: { load: moq_wire.load, table: wireTable, cases: cases.moq_wire },
	};
	const lines = await suite({ packages, kept: { load: kept.load, table: keptTable }, raw, read, collect, consumer, only });
	if (!only || only === "misuse") {
		decoder();
		if (elsewhere) {
			await threads(raw.slab, elsewhere);
			lines.push("threads: refused");
		}
	}
	if (elsewhere && (!only || only === "kept")) {
		await borrowed(raw.kept, elsewhere);
		lines.push("threads: refused, and each borrow stands");
	}
	return lines;
}

// By each two bytes, and what the Unicode Standard has as the ends of what is well formed.
function decoder() {
	const accepts = (...bytes) => {
		try {
			return utf8.decode(Uint8Array.from(bytes));
		} catch (error) {
			if (error instanceof TypeError) return undefined;
			throw error;
		}
	};
	for (let first = 0; first < 256; first++) {
		for (let second = 0; second < 256; second++) {
			const want = first < 0x80 && second < 0x80 ? String.fromCharCode(first, second) :
				first >= 0xc2 && first <= 0xdf && second >= 0x80 && second <= 0xbf ? String.fromCharCode((first & 31) << 6 | second & 63) : undefined;
			if (accepts(first, second) !== want) throw new Error(`UTF-8 of ${first} ${second}`);
		}
	}
	const rows = [
		[[0xe0, 0xa0, 0x80], "\u0800"], [[0xe0, 0x9f, 0xbf]], [[0xed, 0x9f, 0xbf], "\ud7ff"], [[0xed, 0xa0, 0x80]], [[0xee, 0x80, 0x80], "\ue000"],
		[[0xef, 0xbb, 0xbf], "\ufeff"], [[0xef, 0xbf, 0xbf], "\uffff"], [[0xf0, 0x90, 0x80, 0x80], "\u{10000}"], [[0xf0, 0x8f, 0xbf, 0xbf]],
		[[0xf4, 0x8f, 0xbf, 0xbf], "\u{10ffff}"], [[0xf4, 0x90, 0x80, 0x80]], [[0xf5, 0x80, 0x80, 0x80]], [[0xe2, 0x82]], [[0xf0, 0x9f, 0xa6]],
		[[0xf0, 0x9f, 0xa6, 0x80], "\u{1f980}"], [[0xe2, 0x28, 0xa1]], [[0x80]], [[0xff]],
	];
	for (const [bytes, want] of rows) if (accepts(...bytes) !== want) throw new Error(`UTF-8 of ${bytes}`);
	const long = "aé🦀".repeat(5000);
	if (utf8.decode(new TextEncoder().encode(long)) !== long) throw new Error("a long text");
}

async function threads(raw, elsewhere) {
	const api = await slab.load();
	const cache = api.slab.Cache.new(64, 4, 1000n);
	const own = raw["Cache::new"](64, 4, 1000n);
	const uses = [
		() => api.slab.Cache.used(cache),
		() => api.slab.Cache.new(64, 4, 1n),
		() => cache[Symbol.dispose](),
		() => raw["Cache::used"](own),
		() => raw["::free"](own),
	];
	for (const use of uses) refused(use, elsewhere);
	if (raw["Cache::used"](own) !== 0n) throw new Error("a refused call did something");
	if (api.slab.Cache.used(cache) !== 0n) throw new Error("a refused disposal took the handle");
}

function refused(use, elsewhere) {
	try {
		elsewhere(use);
	} catch (error) {
		if (error.message.includes("another thread")) return;
		throw error;
	}
	throw new Error(`another thread did ${use}`);
}

// Another thread neither reads nor ends a borrow, nor what lends it.
async function borrowed(raw, elsewhere) {
	const api = await kept.load();
	const { Page, Reader, sum } = api.kept;
	const page = Page.new(api.borrowBytes(new Uint8Array([1, 2])));
	const reader = Page.reader(page);
	const own = raw["Page::reader"](raw["Page::new"](new Uint8Array([3])));
	const uses = [
		() => Reader.next(reader),
		() => sum(reader),
		() => reader[Symbol.dispose](),
		() => page[Symbol.dispose](),
		() => raw["Reader::next"](own),
		() => raw["::free"](own),
	];
	for (const use of uses) refused(use, elsewhere);
	if (raw["Reader::next"](own) !== 3 || sum(reader) !== 3n) throw new Error("a refused call did something");
	Page.push(page, 3);
}
