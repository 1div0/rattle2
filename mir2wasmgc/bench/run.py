#!/usr/bin/env python3
"""Compares what `mir2wasmgc` writes with the WebAssembly of `mir2llvm` and `mir2rs`, and the handwritten JavaScript of `moq/js`: how
large each is, gzipped with its glue, and how fast in Node, Bun and headless Chromium. It also says what a copy of bytes into a module
costs, and what requests take through the whole packages of the first two.

With `web`, it instead times MoQ's receive and publish loops through the engines' streams and Chromium's WebCodecs, with each way to
give a module a payload. `web.mjs` has the loops.

Either takes a few minutes once all is built, and leaves the numbers in `.tmp/gc-bench/found.json` or `web.json`. `just gc-bench`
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
OUT = REPO / ".tmp/gc-bench"
TESTS = REPO / "mir2wasmgc/tests/run"
ENGINES = {
    "Node": ["node", TESTS / "run.mjs"],
    "Bun": ["bun", TESTS / "run.mjs"],
    "Chromium": ["node", TESTS / "browser.mjs"],
}
# The functions that take bytes and give a number, of which the modules of all kinds here have just these.
CASES = {
    "varint": ["value", "rest", "size", "written"],
    "moq_auth": [f"{it}_cases" for it in "claims text grant wire lease".split()],
    "moq_wire": [
        f"{it}_cases"
        for it in "lite ietf message clock ledger paths times codes objects options ranges requests adverts sessions announces".split()
    ],
    "moq_route": [f"{it}_cases" for it in "mesh hub drain tree moved".split()],
    "moq_mux_core": [f"{it}_cases" for it in "annexb av1 fmp4 times".split()],
    "slab": [f"{it}_cases" for it in "cache store".split()],
    "moq_track": [f"{it}_cases" for it in "ahead asked datagram heads late moves engine quiet cache wanted".split()],
    "qmux": [f"{it}_cases" for it in "pair wire".split()],
    "moq_json": [f"{it}_cases" for it in "frames window".split()],
    "moq_msf": [f"{it}_cases" for it in "inits tracks values".split()],
}
FEATURES = "gc reference-types simd bulk-memory multivalue nontrapping-float-to-int sign-ext mutable-globals".split()
# V1 omits destructors that only free memory. Both versions can go through wasm-opt.
KINDS = {
    "gc V0": ("v0", None),
    "gc V1": ("v1", None),
    "gc V0 -Oz": ("v0", "-Oz"),
    "gc V0 -O3": ("v0", "-O3"),
    "gc V1 -Oz": ("v1", "-Oz"),
    "gc V1 -O3": ("v1", "-O3"),
    "llvm -Oz": ("llvm", "-Oz"),
    "llvm -O3": ("llvm", "-O3"),
}
TIMED = ["gc V0", "gc V1", "gc V1 -Oz", "gc V1 -O3", "llvm -Oz", "llvm -O3"]
# Whole packages of the exports that `snek js` gives a crate by default, or of these.
WIRE = "moq_wire::messages::"
PACKAGES = {
    "moq_auth": ("moq_auth", []),
    "moq_wire": ("moq_wire", []),
    "moq_wire, read": ("moq_wire", [WIRE + "read"]),
    "moq_wire, read and write": ("moq_wire", [WIRE + "read", WIRE + "write"]),
    "moq_route": ("moq_route", []),
    "moq_track": ("moq_track", []),
    "qmux": ("qmux", []),
}


def example(name):
    return REPO / os.environ.get("CARGO_TARGET_DIR", "target") / "release/examples" / name


def run(*command, **options):
    return subprocess.run([str(it) for it in command], check=True, stdout=subprocess.PIPE, text=True, **options).stdout


def optimize(source, level, path):
    run("wasm-opt", *(f"--enable-{it}" for it in FEATURES), level, source, "-o", path)
    return path


def paths(crate):
    """The exports that all kinds have, by their paths. A leaf of a crate isn't in its Rust."""
    if crate == "collections":
        text = (REPO / "rattle/collections/snek.toml").read_text()
        return [it for it in sorted(set(text.split('"'))) if it.startswith("collections::maps::")]
    names = CASES.get(crate, [])
    exports = tomllib.loads((REPO / "rattle" / crate / "snek.toml").read_text())["rs"]["exports"] if names else []
    return [next(path for path in exports if path.rsplit("::", 1)[1] == it) for it in names]


def is_fresh(module, name, crate):
    """Whether this example made it of what the crate has now. The name of each file says what else went in, but for `paths`."""
    made = [example(name), Path(__file__), REPO / "rattle" / crate / "mir/rpkg.sha256", REPO / "rattle" / crate / "snek.toml"]
    return module.exists() and module.stat().st_mtime > max(it.stat().st_mtime for it in made)


def llvm_package(crate, folder, level, exports=()):
    """The package that `mir2llvm` makes of these exports, or of all."""
    module = folder / "index.wasm"
    if is_fresh(module, "web", crate):
        return module
    flags = [flag for it in exports for flag in ("--export", it)]
    run(example("web"), folder, f"rattle/{crate}", *(["--size"] if level == "-Oz" else []), *flags, cwd=REPO)
    return module


def translate(crate, kind, is_whole=False):
    """A module, which has all of a crate's exports if `is_whole`. That of `comb` or of a map also says how to call it."""
    version, level = KINDS[kind]
    path = OUT / f"{crate}-{'whole-' if is_whole else ''}{kind.replace(' ', '')}.wasm"
    exports = [] if is_whole else paths(crate)
    if version == "llvm":
        return llvm_package(crate, path.with_suffix(""), level, exports)
    if is_fresh(path, "translate", crate):
        return path
    flags = ["opt"] if version == "v1" else []
    flags += [f"only={it}" for it in exports]
    if crate in ("comb", "collections") and not is_whole:
        flags.append("described")
    made = path.with_suffix(".tmp")
    run(example("translate"), REPO / "rattle" / crate, made, *flags)
    if "described" in flags:
        made.with_name(made.name + ".json").rename(path.with_name(path.name + ".json"))
    if level is not None:
        optimize(made, level, made)
    # A run that was stopped leaves no module that seems done.
    return made.rename(path)


def moq_js(name):
    """Bundles what a benchmark calls of `moq/js`'s handwritten varints."""
    found = OUT / f"moq-{name}.js"
    run("bun", "build", "--minify", "--format=esm", "--target=browser", f"--outfile={found}", HERE / f"moq-{name}.ts")
    return found


def player_sizes():
    """Compare actual packages with a benchmark-only restriction of their dispatches."""
    sizes = {}
    for name, exports in (("all", []), ("read", ["read"]), ("both", ["read", "write"]),
                          ("seven-read", ["read"]), ("player", ["read", "write"])):
        folder = OUT / f"wire-{name}"
        flags = ["player"] if name in ("seven-read", "player") else []
        run(example("translate"), REPO / "rattle/moq_wire", folder, "package", *flags, *(f"only=moq_wire::messages::{it}" for it in exports))
        files = [folder / f"index.{ext}" for ext in ("wasm", "mjs", "json")]
        sizes[name] = {"wasm": gzipped(files[0]), "runtime": gzipped(*files)}
    return sizes


def package_sizes(name):
    """What a page loads of one package by each translator, and where that is. Both have the same exports."""
    crate, exports = PACKAGES[name]
    folder = OUT / "packages" / name.replace(", ", "-").replace(" ", "-")
    folders = {it: folder / it.replace(" ", "") for it in ("gc", "llvm -Oz", "llvm -O3")}
    folder.mkdir(parents=True, exist_ok=True)
    run(example("translate"), REPO / "rattle" / crate, folders["gc"], "package", *(f"only={it}" for it in exports))
    own = [it["export"] for it in json.loads((folders["gc"] / "index.json").read_text())["functions"]]
    for level in ("-Oz", "-O3"):
        llvm_package(crate, folders[f"llvm {level}"], level, own)
    found = {}
    for kind, it in folders.items():
        files = [it / file for file in ("index.wasm", "index.mjs", "index.json", "shared.mjs")]
        found[kind] = {"folder": str(it), "exports": len(own), "wasm": gzipped(files[0]), "runtime": gzipped(*files)}
    return found


def rust(crate, profile):
    """The WebAssembly that rustc makes of `mir2rs`'s Rust, and what `wasm-opt` makes of that."""
    folder = HERE if crate not in ("comb", "varint") else REPO / "rattle/mir2wasm/bench"
    target = REPO / f".tmp/gc-bench-target/{crate}-{profile}"
    command = ["cargo", "build", "-q", "--manifest-path", folder / "Cargo.toml", "--target", "wasm32-wasip1", "--locked"]
    run(*command, "--profile", profile, "--features", crate, env=os.environ | {"CARGO_TARGET_DIR": str(target)})
    level = {"release": "-O3", "small": "-Oz"}[profile]
    path = OUT / f"{crate}-rust{level}.wasm"
    return optimize(target / "wasm32-wasip1" / profile / "bench.wasm", level, path)


# What `web.mjs` calls of frames.mir.
FRAMES = [f"bench::{it}" for it in "frame datagram put_frame put_datagram turn".split()]
WEB_RUNS = 3
# How V8 says what a collection did: when, the megabytes before and after, its pause, and the steps of marking ahead of that.
COLLECTION = re.compile(r"\] +(\d+) ms: .*?([\d.]+) \([\d.]+\) -> ([\d.]+) \([\d.]+\) MB.*?, ([\d.]+) / [\d.]+ ms(?: +\(\+ ([\d.]+) ms in)?")


def web_files():
    """The modules that `web.mjs` times, and `moq/js`'s varints."""
    with_frames = f"with={HERE / 'frames.mir'}"
    # What has each function, and the flags for `translate`.
    wanted = {
        "wire": ("moq_wire", [with_frames, *(f"only={it}" for it in FRAMES)]),
        "mux": ("moq_mux_core", ["only=moq_mux_core::annexb::next_unit"]),
        "read": ("moq_wire", ["only=moq_wire::messages::read"]),
    }

    def one(name):
        crate, flags = wanted[name]
        module = OUT / f"web-{name}.wasm"
        run(example("translate"), REPO / "rattle" / crate, module, "opt", *flags)
        optimize(module, "-O3", module)
        return str(module)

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
        return {"js": str(moq_js("headers")), **dict(zip(wanted, pool.map(one, wanted))), **more.result()}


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
    argument = {"glue": str(HERE.parent / "glue.mjs"), **web_files()}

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
    if sys.argv[1:] not in ([], ["web"]):
        raise SystemExit("run.py [web]")
    OUT.mkdir(parents=True, exist_ok=True)
    run("cargo", "build", "-q", "--release", "-p", "mir2wasmgc", "-p", "mir2llvm", "--examples", cwd=REPO)
    if sys.argv[1:] == ["web"]:
        return web()
    glue = OUT / "glue.js"
    run("bun", "build", "--minify", "--format=esm", f"--outfile={glue}", HERE.parent / "glue.mjs")
    micro = OUT / "micro.wasm"
    run("wasm-as", *(f"--enable-{it}" for it in FEATURES), HERE / "micro.wat", "-o", micro)
    crates = ["comb", *CASES]
    with ThreadPoolExecutor(8) as pool:
        ours = {(crate, kind): pool.submit(translate, crate, kind) for crate in crates for kind in KINDS}
        ours |= {("collections", kind): pool.submit(translate, "collections", kind) for kind in TIMED}
        whole = {(crate, kind): pool.submit(translate, crate, kind, True) for crate in crates for kind in KINDS}
        packages = {it: pool.submit(package_sizes, it) for it in PACKAGES}
        moq = pool.submit(moq_js, "varint")
        natives = {(crate, it): pool.submit(rust, crate, it) for crate in crates for it in ("release", "small")}
        ours, whole, natives = ({key: it.result() for key, it in all.items()} for all in (ours, whole, natives))
        moq = moq.result()
        packages = {name: it.result() for name, it in packages.items()}

    player = player_sizes()

    # With what puts bytes into a module. That of Rust needs the same, and JavaScript nothing.
    sizes = {}
    for crate in crates:
        own = sizes[crate] = {}
        if crate == "varint":
            own["moq/js"] = {"same exports": gzipped(moq), "all": gzipped(moq)}
        for profile, name in (("small", "rust -Oz"), ("release", "rust -O3")):
            own[name] = {"same exports": gzipped(natives[crate, profile], glue)}
        for kind in KINDS:
            # A module of `comb` for the clock has more than its exports.
            some = whole if crate == "comb" else ours
            own[kind] = {"same exports": gzipped(some[crate, kind], glue), "all": gzipped(whole[crate, kind], glue)}
    print(f"bytes, gzipped with {gzipped(glue)} of glue: of the same exports, and of all")
    for crate, own in sizes.items():
        for kind, it in own.items():
            print(f"  {crate:9} {kind:12} {it['same exports']:8} {it.get('all', ''):8}")
    print("moq_wire packages, gzipped Wasm and all three runtime files:", player)
    print("packages: exports, gzipped Wasm, and all four runtime files")
    for name, kinds in packages.items():
        for kind, it in kinds.items():
            print(f"  {name:25} {kind:9} {it['exports']:3} {it['wasm']:8} {it['runtime']:8}")

    work = {}
    for crate in [*crates, "collections"]:
        files = {"moq/js": moq} if crate == "varint" else {}
        if crate != "collections":
            files |= {"rust -O3": natives[crate, "release"], "rust -Oz": natives[crate, "small"]}
        files |= {kind: ours[crate, kind] for kind in TIMED}
        files = {kind: str(it) for kind, it in files.items()}
        work[crate] = {"files": files, "mir": str(REPO / "rattle" / crate / "mir"), "functions": CASES.get(crate, [])}
    argument = json.dumps({"glue": str(glue), "crates": work, "micro": str(micro), "player": str(OUT / "wire-player"),
                           "packages": {name: {kind: it["folder"] for kind, it in packages[name].items()} for name in ("moq_auth", "moq_wire")}})
    print("load average", *os.getloadavg(), flush=True)
    with ThreadPoolExecutor() as pool:
        all_ = {engine: pool.submit(run, *command, HERE / "bench.mjs", argument) for engine, command in ENGINES.items()}
        times = {engine: json.loads(it.result()) for engine, it in all_.items()}
    print("load average", *os.getloadavg())
    (OUT / "found.json").write_text(json.dumps({"sizes": sizes, "times": times, "wire": player, "packages": packages}, indent=1))

    for engine, found in times.items():
        print(f"{engine}: nanoseconds, and for moq the geometric mean of each function's time beside mir2rs's")
        micro_, requests = found.pop("micro"), found.pop("requests")
        for crate, functions in found.items():
            if crate not in ("comb", "varint", "collections"):
                kinds = next(iter(functions.values()))["given"]
                for kind in kinds:
                    total = sum(it["given"][kind] for it in functions.values()) / 1e6
                    beside = mean([it["given"][kind] / it["given"]["rust -O3"] for it in functions.values()])
                    print(f"  {crate:11} {'every fifth':16} {kind:12} {total:9.2f} ms {beside:6.2f}x")
                continue
            for function, ways in functions.items():
                for way, kinds in ways.items():
                    print(f"  {crate:11} {function:16} {way:6}", *(f"{kind} {it:.1f}" for kind, it in kinds.items()), sep="  ")
        for length, copies in micro_["copies"].items():
            print(f"  {length:>6} bytes ", *(f"{way} {it:.1f}" for way, it in copies.items()), sep="  ")
        for name, ways in requests.items():
            print(f"  {name:24}", *(f"{way} {it:.0f}" for way, it in ways.items()), sep="  ")
        print("  a read of a struct", *(f"{way} {it:.2f}" for way, it in micro_["casts"].items()), sep="  ")


if __name__ == "__main__":
    main()
