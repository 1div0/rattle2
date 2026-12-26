// What test.sh bundles for host.cpp, which has these globals.
import { run } from "./react-native.mjs";

const [folder, only] = globalThis.arguments;
const { read, collect, elsewhere } = globalThis;
run({ read: (crate, file) => read(`${folder}/${crate}/${file}`), collect, elsewhere, only }).then(
	(lines) => {
		lines.forEach((it) => print(it));
		globalThis.done = true;
	},
	(error) => print(`${error.message}\n${error.stack}`),
);
