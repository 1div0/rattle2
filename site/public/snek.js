// The snake in the hero. It drives itself around the text to each platform and language, until someone steers.
const field = document.querySelector(".field");
const canvas = field.querySelector("canvas");
const brush = canvas.getContext("2d");
const items = [...document.querySelectorAll(".menu li")];
const controls = document.querySelector(".controls");
const [steer, pause] = controls.querySelectorAll("button");
const status = controls.querySelector("[role=status]");

const INK = "#16261b";
const GREEN = "#3fae5f";
const YELLOW = "#ffd84d";
const RED = "#ea4a33";
const PAPER = "#f3fcf6";
const TICK = 105;
// Right, down, left, up, so that an index is also a number of quarter turns.
const TURNS = [[1, 0], [0, 1], [-1, 0], [0, -1]];
const APPLE = ["...kg...", ".kkgkk..", "krrrrrk.", "krwrrrrk", "krrrrrrk", "krrrrrrk", ".krrrrk.", "..kkkk.."];
const COLORS = { k: INK, g: GREEN, r: RED, w: PAPER };

// A pixel of the art, a cell of 8 by 8 of those, and the grid.
let unit, cell, columns, rows, walls, birth;
let snake, heading, growth, food, eaten, ticks = 0;
let isSteered = false, isPaused = matchMedia("(prefers-reduced-motion: reduce)").matches, isVisible = true;

const at = (x, y) => y * columns + x;
const inside = (x, y) => x >= 0 && y >= 0 && x < columns && y < rows;
const isFree = (x, y) => inside(x, y) && !walls[at(x, y)];
// What the snake is on once it moved. Its tail leaves a cell then, unless it grows.
const stays = () => growth ? snake : snake.slice(0, -1);
const isSnake = (x, y, cells = snake) => cells.some(it => it[0] === x && it[1] === y);

function layout() {
	const box = field.getBoundingClientRect();
	const scale = devicePixelRatio || 1;
	unit = box.width < 700 ? 3 : 4;
	cell = unit * 8;
	columns = Math.floor(box.width / cell);
	rows = Math.floor(box.height / cell);
	birth = columns < 30 ? 8 : 14;
	field.style.setProperty("--cell", `${cell}px`);
	canvas.width = Math.round(box.width * scale);
	canvas.height = Math.round(box.height * scale);
	brush.setTransform(scale, 0, 0, scale, 0, 0);

	// Each line of text is a wall of its own, so the snake can go into the room beside a short one.
	walls = new Uint8Array(columns * rows);
	for (const it of field.querySelectorAll("[data-wall]")) {
		const range = document.createRange();
		range.selectNodeContents(it);
		for (const line of it.matches("h1, p") ? range.getClientRects() : [it.getBoundingClientRect()]) {
			const left = Math.floor((line.left - box.left - 6) / cell), right = Math.floor((line.right - box.left + 6) / cell);
			const top = Math.floor((line.top - box.top + 4) / cell), bottom = Math.floor((line.bottom - box.top - 4) / cell);
			for (let y = top; y <= bottom; y++) for (let x = left; x <= right; x++) if (inside(x, y)) walls[at(x, y)] = 1;
		}
	}
	start();
}

// Lays the snake out along the first free row above the bottom that has room for it.
function start() {
	for (let length = birth; length > 1; length--) {
		for (let y = rows - 3; y >= 0; y--) {
			for (let x = columns - 1; x >= length + 1; x--) {
				const cells = Array.from({ length: length + 2 }, (_, i) => [x - i, y]);
				if (cells.every(([x, y]) => isFree(x, y))) {
					snake = cells.slice(2);
					heading = 0;
					growth = 0;
					eaten = 0;
					for (const it of items) it.className = "";
					return feed();
				}
			}
		}
	}
	snake = null;
}

// How far each cell is from here, around the walls and the snake.
function distances([x, y]) {
	const far = new Int32Array(columns * rows).fill(-1);
	const blocked = Uint8Array.from(walls);
	for (const it of stays()) blocked[at(...it)] = 1;
	far[at(x, y)] = 0;
	const queue = [[x, y]];
	for (const [x, y] of queue) {
		for (const [dx, dy] of TURNS) {
			const to = [x + dx, y + dy];
			if (!inside(...to) || far[at(...to)] >= 0 || blocked[at(...to)]) continue;
			far[at(...to)] = far[at(x, y)] + 1;
			queue.push(to);
		}
	}
	return far;
}

function feed() {
	const name = items[eaten].textContent;
	brush.font = `${unit * 6}px Jersey, monospace`;
	const reach = Math.ceil((brush.measureText(name).width / 2 + unit * 2) / cell - 0.5);
	const far = distances(snake[0]);
	const reachable = [], roomy = [];
	for (let y = 1; y < rows; y++) {
		for (let x = 0; x < columns; x++) {
			if (far[at(x, y)] < 5 || isSnake(x, y)) continue;
			reachable.push([x, y]);
			let hasRoom = y < rows - 1;
			for (let i = -reach; i <= reach; i++) hasRoom &&= isFree(x + i, y - 1) && isFree(x + i, y);
			if (hasRoom) roomy.push([x, y]);
		}
	}
	const from = roomy.length ? roomy : reachable;
	food = from.length ? { cell: from[Math.floor(Math.random() * from.length)], name } : null;
	items[eaten].className = "next";
}

function drive() {
	const [x, y] = snake[0];
	const ahead = [heading, (heading + 1) % 4, (heading + 3) % 4];
	const open = ahead.filter(it => {
		const to = [x + TURNS[it][0], y + TURNS[it][1]];
		return isFree(...to) && !isSnake(...to, stays());
	});
	if (!open.length) return null;
	const next = it => at(x + TURNS[it][0], y + TURNS[it][1]);
	const far = food && distances(food.cell);
	const useful = far ? open.filter(it => far[next(it)] >= 0) : [];
	if (useful.length) return useful.reduce((best, it) => far[next(it)] < far[next(best)] ? it : best);
	// Cut off from the food, it goes where there is the most room.
	const room = it => distances([x + TURNS[it][0], y + TURNS[it][1]]).reduce((sum, far) => sum + (far >= 0), 0);
	return open.map(it => [room(it), it]).reduce((best, it) => it[0] > best[0] ? it : best)[1];
}

function step() {
	ticks++;
	if (isSteered) {
		const to = [snake[0][0] + TURNS[heading][0], snake[0][1] + TURNS[heading][1]];
		// As snek does with MIR, it refuses a bad move by name, and never makes it.
		const problem = !inside(...to) ? "edge" : walls[at(...to)] ? "wall" : isSnake(...to, stays()) ? "snek" : "";
		say(problem ? `refused: ${problem}` : "arrow keys, or tap");
		if (problem) return;
	} else {
		const turn = drive();
		if (turn === null) {
			// It is stuck, so it sheds until it isn't.
			growth = 0;
			if (snake.length > 3) snake.pop();
			else start();
			return;
		}
		heading = turn;
	}
	const [dx, dy] = TURNS[heading];
	snake.unshift([snake[0][0] + dx, snake[0][1] + dy]);
	if (growth > 0) growth--;
	else snake.pop();
	if (food && snake[0].join() === food.cell.join()) {
		items[eaten].className = "eaten";
		growth += columns < 30 ? 1 : 3;
		if (++eaten === items.length) {
			eaten = 0;
			growth = 0;
			snake.length = Math.min(snake.length, birth);
			for (const it of items) it.className = "";
		}
		feed();
	} else if (!food) feed();
}

const dot = (color, x, y, width, height) => {
	brush.fillStyle = color;
	brush.fillRect(x * unit, y * unit, width * unit, height * unit);
};

// A line as wide as this through the middle of each cell from one to another.
function tube(color, from, to, inset) {
	brush.fillStyle = color;
	for (let i = from; i <= to; i++) {
		const [x, y] = snake[i], [a, b] = snake[Math.max(i - 1, 0)];
		const size = cell - 2 * inset * unit;
		brush.fillRect(Math.min(x, a) * cell + inset * unit, Math.min(y, b) * cell + inset * unit, Math.abs(x - a) * cell + size, Math.abs(y - b) * cell + size);
	}
}

// Draws in a cell whose right side is where this one goes.
function turned([x, y], turn, draw) {
	brush.save();
	brush.translate((x + 0.5) * cell, (y + 0.5) * cell);
	brush.rotate(turn * Math.PI / 2);
	draw();
	brush.restore();
}

function draw() {
	brush.clearRect(0, 0, canvas.width, canvas.height);
	if (!snake) return;

	if (food) {
		const [x, y] = food.cell;
		const bob = ticks % 8 < 4 ? 0 : 1;
		APPLE.forEach((row, j) => [...row].forEach((it, i) => COLORS[it] && dot(COLORS[it], x * 8 + i, y * 8 + j - bob, 1, 1)));
		brush.font = `${unit * 6}px Jersey, monospace`;
		brush.textAlign = "center";
		brush.textBaseline = "middle";
		const width = Math.ceil(brush.measureText(food.name).width / unit / 2) * 2 + 4;
		const left = x * 8 + 4 - width / 2, top = y * 8 - 8 - bob;
		dot(INK, left, top, width, 7);
		brush.fillStyle = PAPER;
		brush.fillText(food.name, (x * 8 + 4) * unit, (top + 3.6) * unit);
	}

	const last = snake.length - 1;
	const body = Math.max(last - 2, 0);
	tube(INK, 1, body, 1);
	tube(GREEN, 1, body, 2);
	// Whole cells, counted from the tail, so that the pattern stays on the snake as it moves.
	for (let i = 1; i <= body; i++) {
		if ((last - i + ticks) % 2) continue;
		const [x, y] = snake[i];
		dot(YELLOW, x * 8 + 3, y * 8 + 2, 2, 4);
		dot(YELLOW, x * 8 + 2, y * 8 + 3, 4, 2);
	}

	// The rattle.
	for (let i = body + 1; i <= last; i++) {
		const [x, y] = snake[i], [a, b] = snake[i - 1];
		const turn = TURNS.findIndex(([dx, dy]) => x + dx === a && y + dy === b);
		const size = last - i;
		const shake = isPaused || ticks % 2 ? 0 : size ? 1 : -1;
		turned([x, y], turn, () => {
			dot(INK, -4, -2 - size + shake, 9, 4 + 2 * size);
			dot(YELLOW, -3, -1 - size + shake, 3, 2 + 2 * size);
			dot(YELLOW, 1, -1 - size + shake, 3, 2 + 2 * size);
		});
	}

	turned(snake[0], heading, () => {
		if (ticks % 14 < 4) {
			dot(RED, 4, -0.5, 3, 1);
			dot(RED, 7, -1.5, 1, 1);
			dot(RED, 7, 0.5, 1, 1);
		}
		dot(INK, -5, -4, 9, 8);
		dot(INK, -4, -5, 7, 10);
		dot(INK, 4, -3, 1, 6);
		dot(GREEN, -6, -2, 4, 4);
		dot(GREEN, -4, -4, 7, 8);
		dot(GREEN, 3, -3, 1, 6);
		for (const side of [-4, 1]) {
			dot(PAPER, -1, side, 3, 3);
			dot(INK, 0, side + (side < 0 ? 1 : 0), 2, 2);
		}
	});
}

function say(text) {
	if (status.textContent !== text) status.textContent = text;
}

function show() {
	steer.setAttribute("aria-pressed", isSteered);
	pause.setAttribute("aria-pressed", isPaused);
	steer.textContent = isSteered ? "Let it drive" : "Steer";
	pause.textContent = isPaused ? "Play" : "Pause";
	if (!isSteered) say("");
	draw();
}

steer.addEventListener("click", () => {
	isSteered = !isSteered;
	if (isSteered) isPaused = false;
	show();
});
pause.addEventListener("click", () => {
	isPaused = !isPaused;
	show();
});

function turn(to) {
	// It can't turn back into its own neck.
	if ((to + 2) % 4 !== heading) heading = to;
}
addEventListener("keydown", it => {
	const to = ["ArrowRight", "ArrowDown", "ArrowLeft", "ArrowUp"].indexOf(it.key);
	if (!isSteered || to < 0) return;
	it.preventDefault();
	turn(to);
});
field.addEventListener("pointerdown", it => {
	if (!isSteered || !snake || it.target.closest("a, button")) return;
	const box = field.getBoundingClientRect();
	const x = it.clientX - box.left - (snake[0][0] + 0.5) * cell, y = it.clientY - box.top - (snake[0][1] + 0.5) * cell;
	turn(heading % 2 ? (x > 0 ? 0 : 2) : (y > 0 ? 1 : 3));
});

let before = 0;
function frame(now) {
	requestAnimationFrame(frame);
	if (isPaused || !isVisible || !snake || now - before < TICK) return;
	before = now;
	step();
	draw();
}

const copy = document.querySelector("[data-prompt]");
copy.addEventListener("click", async () => {
	const label = copy.textContent;
	try {
		await navigator.clipboard.writeText(copy.dataset.prompt);
		copy.textContent = "Copied";
	} catch {
		copy.textContent = "Couldn’t copy";
	}
	setTimeout(() => copy.textContent = label, 1600);
});

document.fonts.load("20px Jersey").finally(() => {
	let width = 0;
	new ResizeObserver(() => {
		// On a phone the address bar changes the height as one scrolls, which shouldn't start it again.
		if (field.clientWidth === width) return;
		width = field.clientWidth;
		layout();
		// A still picture has something eaten too.
		if (isPaused && snake) for (let i = 0; i < 90; i++) step();
		show();
	}).observe(field);
	new IntersectionObserver(([it]) => isVisible = it.isIntersecting).observe(field);
	controls.hidden = false;
	requestAnimationFrame(frame);
});
