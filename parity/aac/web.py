#!/usr/bin/env python3
"""Compare AAC kernels in WebAssembly from `mir2rs` with and without SIMD.
Report sizes and the least time per call in Node and Bun.

    just aac-web
"""

import gzip
import json
import os
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
OUT = REPO / ".tmp/aac/web"
# Not all that wasm-opt knows, since an engine may lack what it would write then.
FEATURES = "gc reference-types simd bulk-memory multivalue nontrapping-float-to-int sign-ext mutable-globals".split()


def run(*command, **options):
    return subprocess.run([str(it) for it in command], check=True, stdout=subprocess.PIPE, text=True, **options).stdout


def optimize(level, source, path):
    run("wasm-opt", *(f"--enable-{it}" for it in FEATURES), level, source, "-o", path)


def module(names, has_vectors, profile):
    name = f"{'-'.join(names)}-{'simd128' if has_vectors else 'scalar'}-{profile}"
    target = OUT / "target" / name
    environment = os.environ | {"CARGO_TARGET_DIR": str(target)}
    environment["RUSTFLAGS"] = "-C target-feature=+simd128" if has_vectors else ""
    command = ["cargo", "build", "-q", "--manifest-path", HERE / "web/Cargo.toml", "--target", "wasm32-unknown-unknown"]
    run(*command, "--profile", profile, "--features", ",".join(names), env=environment)
    path = OUT / f"{name}.wasm"
    level = "-O3" if profile == "release" else "-Oz"
    built = target / "wasm32-unknown-unknown" / profile / "parity_aac_web.wasm"
    optimize(level, built, path)
    return path


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    choices = [["dsp"], ["bits"], ["dsp", "bits"]]
    kinds = [(vectors, profile) for vectors in (False, True) for profile in ("release", "small")]
    with ThreadPoolExecutor(4) as pool:
        modules = {(*names, *kind): pool.submit(module, names, *kind) for names in choices for kind in kinds}
        modules = {key: it.result() for key, it in modules.items()}
    print("bytes, and gzipped")
    for names in choices:
        for vectors, profile in kinds:
            kind = f"mir2rs, {'simd128' if vectors else 'scalar'}, {profile}"
            data = modules[(*names, vectors, profile)].read_bytes()
            print(f"  {' and '.join(names):12} {kind:24} {len(data):7} {len(gzip.compress(data, 9)):7}")
    timed = [modules["dsp", "bits", vectors, "release"] for vectors in (False, True)]
    for engine in ("node", "bun"):
        found = json.loads(run(engine, HERE / "web.mjs", *timed))
        print(f"{engine}: nanoseconds of mir2rs without and with simd128")
        for name, times in found.items():
            print(f"  {name:14}", *(f"{round(it):9}" for it in times))


if __name__ == "__main__":
    main()
