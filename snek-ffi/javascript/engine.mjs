// engine.mjs FOLDER [replay | misuse | consumer]
//
// Runs the suite in Node, Bun or Deno, whichever this is, and what only they have: a worker, which is another thread. FOLDER is what
// test.sh made for them.
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { Worker, isMainThread, parentPort, workerData } from "node:worker_threads";
import { suite } from "./suite.mjs";

const [folder, only] = isMainThread ? process.argv.slice(2) : workerData;
const collect = globalThis.Bun ? () => Bun.gc(true) : () => globalThis.gc();
const text = (path) => readFile(path, "utf8");
const cases = JSON.parse(await text(`${folder}/cases.json`));
const at = (crate) => `${folder}/node_modules/${crate}`;
const packages = Object.fromEntries(await Promise.all(Object.keys(cases).map(async (crate) => {
	const { load } = await import(`${at(crate)}/index.mjs`);
	return [crate, { load, table: JSON.parse(await text(`${at(crate)}/index.json`)), cases: cases[crate] }];
})));
const raw = createRequire(import.meta.url)(`${at("slab")}/slab.node`);
const read = (crate, file) => text(`${folder}/${crate}/${file}`).catch(() => undefined);

if (isMainThread) {
	const consumer = await import(`${folder}/consumer.mjs`);
	for (const it of await suite({ packages, raw, read, collect, consumer, only })) console.log(it);
	if (!only || only === "misuse") {
		await threads();
		console.log("threads: each has its own handles");
	}
} else {
	// Another thread loads the same library again, while the first one uses it too.
	parentPort.postMessage(await suite({ packages, raw, read, collect, consumer: null, only: "misuse" }));
}

async function threads() {
	const api = await packages.slab.load();
	const cache = api.slab.Cache.new(64, 4, 1000n);
	// No handle gets to another thread: what comes of it there is another object, which no function takes.
	const native = raw["Cache::new"](64, 4, 1000n);
	const { port1, port2 } = new MessageChannel();
	for (const it of [cache, native]) {
		let copy;
		try {
			copy = structuredClone(it);
			port1.postMessage(it);
		} catch {
			continue;
		}
		for (const use of [() => api.slab.Cache.used(copy), () => raw["Cache::used"](copy)]) {
			try {
				use();
			} catch (error) {
				if (error instanceof TypeError) continue;
				throw error;
			}
			throw new Error("another thread got a handle");
		}
	}
	port1.close();
	port2.close();
	const workers = Array.from({ length: 2 }, () => new Promise((resolve, reject) => {
		const it = new Worker(new URL(import.meta.url), { workerData: [folder] });
		it.on("message", resolve);
		it.on("error", reject);
		it.on("exit", (code) => code && reject(new Error(`a worker ended with ${code}`)));
	}));
	for (let i = 0; i < 1000; i++) api.slab.Cache.advance(cache, BigInt(i));
	await Promise.all(workers);
	if (api.slab.Cache.used(cache) !== 0n) throw new Error("a worker changed a handle of another's");
}
