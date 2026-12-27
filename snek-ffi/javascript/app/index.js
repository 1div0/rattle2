// The app that app.sh makes: it runs the suite once and logs each line after `snek|`, with `snek| done` or `snek| failed` as the last.
import { AppRegistry } from "react-native";
import recorded from "./suite/recorded.json";
import { run } from "./suite/react-native.js";

let started = false;

function App() {
	if (started) return null;
	started = true;
	const say = (text) => text.split("\n").forEach((it) => console.log(`snek| ${it}`));
	run({ read: (crate, file) => recorded[crate][file], collect: () => globalThis.gc?.() }).then(
		(lines) => say([...lines, "done"].join("\n")),
		(error) => say(`${error.message}\n${error.stack}\nfailed`),
	);
	return null;
}

AppRegistry.registerComponent("HelloWorld", () => App);
