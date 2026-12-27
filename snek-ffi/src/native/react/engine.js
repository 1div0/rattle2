// What the API needs of an engine and Hermes lacks.

// The symbol that Babel's `using` looks for then.
if (!Symbol.dispose) Object.defineProperty(Symbol, "dispose", { value: Symbol.for("Symbol.dispose") });

const refuse = () => {
	throw new TypeError("The encoded data was not valid UTF-8");
};

// As `new TextDecoder("utf-8", { fatal: true, ignoreBOM: true })` does it, by the table of the Unicode Standard, 3.9.
export const utf8 = {
	decode(bytes) {
		let text = "";
		let units = [];
		for (let i = 0; i < bytes.length;) {
			const first = bytes[i++];
			let more = 0;
			let point = first;
			let low = 0x80;
			let high = 0xbf;
			if (first >= 0x80) {
				if (first >= 0xc2 && first <= 0xdf) [more, point] = [1, first & 0x1f];
				else if (first >= 0xe0 && first <= 0xef) [more, point] = [2, first & 0xf];
				else if (first >= 0xf0 && first <= 0xf4) [more, point] = [3, first & 0x7];
				else refuse();
				if (first === 0xe0) low = 0xa0;
				if (first === 0xed) high = 0x9f;
				if (first === 0xf0) low = 0x90;
				if (first === 0xf4) high = 0x8f;
			}
			for (; more > 0; more--) {
				const next = bytes[i++];
				if (!(next >= low && next <= high)) refuse();
				point = (point << 6) | (next & 0x3f);
				low = 0x80;
				high = 0xbf;
			}
			if (point > 0xffff) units.push(0xd800 + ((point - 0x10000) >> 10), 0xdc00 + ((point - 0x10000) & 0x3ff));
			else units.push(point);
			// An engine takes only so many arguments.
			if (units.length >= 4096) {
				text += String.fromCharCode.apply(null, units);
				units = [];
			}
		}
		return text + String.fromCharCode.apply(null, units);
	},
};
