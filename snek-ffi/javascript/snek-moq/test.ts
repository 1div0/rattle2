// Replay the combined snek-moq package against Rattle's recorded calls.
// `snek js` owns the binding and package layout. This test deliberately uses
// the same replay engine as mir2llvm's web tests, so every exported function
// is checked with the interpreter's recorded inputs and answers.
// @ts-nocheck

import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { Web } from "../../../mir2llvm/tests/shared.mjs";
import { replay } from "../../../mir2llvm/tests/replay.mjs";

const folder = process.argv[2];
if (!folder) throw new Error("usage: test.ts PACKAGE");
const packageUrl = pathToFileURL(`${folder}/index.mjs`).href;
const { load } = await import(packageUrl);
const api = await load();
const description = JSON.parse(await readFile(`${folder}/index.json`, "utf8"));

const crates = ["moq_wire", "slab", "moq_auth", "moq_mux_core"];
const root = new URL("../../../", import.meta.url);
const text = (path) => readFile(new URL(path, root), "utf8");

for (const crate of crates) {
	const functions = description.functions.filter((it) => it.export.startsWith(`${crate}::`));
	if (functions.length === 0) throw new Error(`${crate} has no snek js exports`);
	const names = new Set(functions.map((it) => it.call));
	const read = async (file) => {
		const source = await text(`rattle/${crate}/mir/${file}`);
		if (file === "calls.txt") {
			const objects = new Set();
			const find = (value, found = []) => {
				if (value && typeof value === "object") {
					if (typeof value.object === "string" && Object.keys(value).length === 1) found.push(value.object);
					else for (const child of Object.values(value)) find(child, found);
				}
				return found;
			};
			const lines = [];
			for (const line of source.split("\n").filter(Boolean)) {
				const item = JSON.parse(line);
				if (item.drop !== undefined) continue;
				if (!names.has(item.call) || find(item.args).some((name) => !objects.has(name))) continue;
				lines.push(line);
				find(item.result).forEach((name) => objects.add(name));
			}
			return lines.join("\n") + "\n";
		}
		// The combined ffi library intentionally exports a subset of each
		// crate's case helpers. Replay only the cases whose function is present.
		return source
			.split("\n")
			.filter((line) => line && names.has(line.split(" ", 1)[0]))
			.join("\n") + "\n";
	};
	const cases = [];
	const seen = await replay(new Web(api, description), functions, read, cases);
	if (seen.calls === 0 || seen.wrong !== 0) {
		throw new Error(`${crate} replay failed: ${JSON.stringify(seen)}`);
	}
	console.log(`${crate}: ${seen.calls} calls, ${seen.wrong} mismatches`);
}
