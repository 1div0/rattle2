#!/usr/bin/env python3
"""Compares what the web backend writes with the WebAssembly of `mir2llvm` and `mir2rs`, and the handwritten JavaScript of `moq/js`: how
large each is, gzipped with its glue, and how fast in Node, Bun and headless Chromium. It also says what a copy of bytes into a module
costs, and what requests take through the whole packages of the first two.

With `web`, it instead times MoQ's receive and publish loops through the engines' streams and Chromium's WebCodecs, with each way to
give a module a payload. `web.mjs` has the loops.

Either takes a few minutes once all is built, and leaves the numbers in `.tmp/web-bench/found.json` or `web.json`. `just web-bench`
gets LLVM and `wasm-opt` first. The first refuses to time anything that doesn't give what Rattle's interpreter gave, `wasm-opt`'s output too,
and the second what gives other bytes than it should."""

import gzip
import json
import math
import os
import re
import statistics
import subprocess
import sys
import tomllib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
OUT = REPO / ".tmp/web-bench"
TESTS = REPO / "mir2llvm/tests/run"
ENGINES = {
    "Node": ["node", TESTS / "run.mjs"],
    "Bun": ["bun", TESTS / "run.mjs"],
    "Chromium": ["node", TESTS / "browser.mjs"],
}
# Binaryen features used for the benchmark module.
FEATURES = "reference-types bulk-memory multivalue nontrapping-float-to-int sign-ext mutable-globals".split()

def example(name):
    return REPO / os.environ.get("CARGO_TARGET_DIR", "target") / "release/examples" / name


def run(*command, **options):
    return subprocess.run([str(it) for it in command], check=True, stdout=subprocess.PIPE, text=True, **options).stdout


def optimize(source, level, path):
    run("wasm-opt", *(f"--enable-{it}" for it in FEATURES), level, source, "-o", path)
    return path


def moq_js(name):
    """Bundle the handwritten JavaScript helper used by the benchmark."""
    found = OUT / f"moq-{name}.js"
    run("bun", "build", "--minify", "--format=esm", "--target=browser", f"--outfile={found}", HERE / f"moq-{name}.ts")
    return found

# What `web.mjs` calls of frames.mir.
FRAMES = [f"bench::{it}" for it in "frame datagram put_frame put_datagram turn".split()]
WEB_RUNS = 3
# How V8 says what a collection did: when, the megabytes before and after, its pause, and the steps of marking ahead of that.
COLLECTION = re.compile(r"\] +(\d+) ms: .*?([\d.]+) \([\d.]+\) -> ([\d.]+) \([\d.]+\) MB.*?, ([\d.]+) / [\d.]+ ms(?: +\(\+ ([\d.]+) ms in)?")


def web_files():
    """The modules that `web.mjs` times, and `moq/js`'s varints."""
    def frames():
        """The same functions by `mir2llvm` and by `mir2rs`, whose Rust takes a while."""
        folder, module = OUT / "frames", OUT / "frames/rust.wasm"
        run(example("frames"), folder, cwd=REPO)
        flags = ["-Copt-level=3", "-Clto=fat", "-Ccodegen-units=1", "-Cpanic=abort", "-Cstrip=symbols", "-Awarnings"]
        flags += ["--edition=2024", "--crate-type=cdylib", "--target=wasm32-wasip1", "--crate-name=frames"]
        run("rustc", *flags, folder / "rust/lib.rs", "-o", module)
        return {"llvm": str(folder / "llvm"), "rust": str(optimize(module, "-O3", module))}

    with ThreadPoolExecutor() as pool:
        more = pool.submit(frames)
        found = more.result()
    # `frames` joins the frame helpers, `next_unit` and `messages::read` into one package.
    module = str(Path(found["llvm"]) / "index.wasm")
    return {"js": str(moq_js("headers")), "wire": module, "mux": module, "read": module, **found}


def heaps(text):
    """What each step of `web.mjs heap` allocated on V8's heap and how long V8 paused for it, for a frame of each variant. V8 says
    megabytes with one decimal, so a step without a collection can be off by a tenth of one."""
    begun = text.index('{"first"')
    whole = json.JSONDecoder().raw_decode(text[begun:])[0]
    lines = [(line, COLLECTION.search(line)) for line in text.splitlines()]
    lines = [(line, *(float(part or 0) for part in it.groups())) for line, it in lines if it is not None]
    shift = next(it[1] for it in lines if "testing" in it[0]) - whole["first"]
    found = {}
    for step in whole["steps"]:
        # A full collection is ahead of each step and another one is behind it. Both take longer than V8's clock is off.
        start, end = step["start"] + shift, step["end"] + shift
        last = [it for it in lines if it[1] <= start + 1][-1][3]
        size, pause = 0.0, 0.0
        for line, at, before, after, stop, steps in [it for it in lines if it[1] > start + 1]:
            size += before - last
            last = after
            if at >= end and "testing" in line:
                break
            pause += stop + steps
        else:
            raise SystemExit(f"no collection ends {step['name']} by {step['variant']}")
        own = {"heap": size * 2**20 / step["frames"], "buffers": step["buffers"], "pause": pause * 1e6 / step["frames"]}
        found.setdefault(step["name"], {})[step["variant"]] = own
    return found


def middle(all):
    """The median of the runs, and the least and the most of them."""
    return {"median": statistics.median(all), "least": min(all), "most": max(all)}


def web():
    argument = {"glue": str(HERE / "bench.mjs"), **web_files()}

    def times(engine):
        text = json.dumps(argument | {"mode": "time"})
        return [json.loads(run(*ENGINES[engine], HERE / "web.mjs", text)) for _ in range(WEB_RUNS)]

    def heap(engine):
        command, flags = ENGINES[engine], ["--expose-gc", "--trace-gc"]
        env = dict(os.environ)
        if engine == "Node":
            command = [command[0], *flags, *command[1:]]
        else:
            env["JS_FLAGS"] = " ".join(flags)
        return heaps(run(*command, HERE / "web.mjs", json.dumps(argument | {"mode": "heap"}), env=env))

    loads = [os.getloadavg()]
    with ThreadPoolExecutor() as pool:
        timed = dict(zip(ENGINES, pool.map(times, ENGINES)))
        loads.append(os.getloadavg())
        # JavaScriptCore doesn't say what it collects.
        heaped = dict(zip(["Node", "Chromium"], pool.map(heap, ["Node", "Chromium"])))

    found = {"load": loads, "heap": heaped, "loops": {}, "copies": {}, "results": {}}
    for engine, runs in timed.items():
        loops = found["loops"][engine] = {}
        for name, first in runs[0]["loops"].items():
            own = loops[name] = {}
            for variant in first["times"]:
                all_ = [it["loops"][name]["times"] for it in runs]
                own[variant] = {
                    "size": first["size"],
                    "time": middle([it[variant]["median"] for it in all_]),
                    "p99": middle([it[variant]["p99"] for it in all_]),
                }
                # `moq/js` has no part in the loops that need more than its varints.
                if "js" in first["times"]:
                    # Each run's quickest way with those, as `js + reuse` saves the buffers that `linear` does too.
                    ways = [it for it in first["times"] if it.split()[0] == "js"]
                    own[variant]["beside js"] = middle([it[variant]["median"] / min(it[way]["median"] for way in ways) for it in all_])
        found["copies"][engine] = {
            size: {it: middle([one["copies"][size][it] for one in runs]) for it in own} for size, own in runs[0]["copies"].items()
        }
        results = [it["results"] for it in runs]
        found["results"][engine] = {
            it: {"numbers": count, "time": middle([one["times"][it] for one in results])} for it, count in results[0]["counts"].items()
        }
    (OUT / "web.json").write_text(json.dumps(found, indent=1))

    print("load average", *loads)
    for engine, loops in found["loops"].items():
        print(f"{engine}: µs for a frame, its 99th percentile, GB/s, and the time beside the quickest way with moq/js's varints in {WEB_RUNS} runs")
        for name, own in loops.items():
            for variant, it in own.items():
                time = it["time"]["median"]
                line = f"  {name:16} {variant:17} {time / 1e3:9.2f} {it['p99']['median'] / 1e3:9.1f} {it['size'] / time if time else 0:7.2f}"
                if (beside := it.get("beside js")) is not None:
                    line += f"   {beside['median']:5.2f} ({beside['least']:.2f} to {beside['most']:.2f})"
                heap_ = found["heap"].get(engine, {}).get(name, {}).get(variant)
                if heap_ is not None:
                    line += f"   heap {heap_['heap']:7.0f} B, buffers {heap_['buffers']:7.0f} B, collector {heap_['pause'] / 1e3:6.2f} µs"
                print(line)
        for size, own in found["copies"][engine].items():
            print(f"  {size:>6} bytes ", *(f"{way} {it['median']:.0f} ns" for way, it in own.items()), sep="  ")
        for way, it in found["results"][engine].items():
            print(f"  {way}: {it['numbers']} values in {it['time']['median']:.0f} ns")


def gzipped(*all):
    return sum(len(gzip.compress(it.read_bytes(), 9)) for it in all)


def mean(all):
    return math.exp(sum(map(math.log, all)) / len(all))


def main():
    arguments = sys.argv[1:]
    if arguments not in ([], ["web"]):
        raise SystemExit("run.py [web]")
    OUT.mkdir(parents=True, exist_ok=True)
    run("cargo", "build", "-q", "--release", "-p", "mir2llvm", "--example", "frames", cwd=REPO)
    return web()


if __name__ == "__main__":
    main()
