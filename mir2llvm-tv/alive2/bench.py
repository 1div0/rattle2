#!/usr/bin/env python3
"""Validates `opt` on each function of a module, with Alive2: see --help. Functions of one module are matched by name.

A function is a leaf if it calls none that the module defines. Without --inline every function is made external, so that none is
specialised for its callers and each stands alone. With it, calls are inlined first (which nothing checks), and `opt` runs on that.
A loop is only checked for --unroll iterations, so its rows are bounded, and never count as validated."""

import argparse
import json
import re
import subprocess
import time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

LIMIT = 60
DEFINE = re.compile(r'^define [^@]*@("[^"]+"|[\w.$-]+)\(.*?^}', re.M | re.S)
CALL = re.compile(r'call [^@\n]*@("[^"]+"|[\w.$-]+)\(')


def functions(text):
    return {m[1].strip('"'): m[0] for m in DEFINE.finditer(text)}


def verdict(output, code):
    if "1 incorrect transformations" in output:
        return "incorrect"
    if "1 correct transformations" in output:
        return "always-ub" if "source function is always UB" in output else "correct"
    if code in (124, 137) or "ERROR: Timeout" in output:
        return "timeout"
    if "Out of memory" in output or "ERROR: SMT Error" in output:
        return "oom"
    if "nsupported" in output or "Could not translate" in output:
        return "unsupported"
    if "Couldn't prove the correctness" in output:
        return "approximated"
    return "error"


def check(job):
    alive, pre, post, name, extra = job
    command = ["/usr/bin/env", "time", "-f", "%U %S %M", alive, f"--func={name}", "--smt-to=55000", "--smt-max-mem=4096"]
    start = time.monotonic()
    done = subprocess.run(["timeout", "-k", "1", str(LIMIT), *command, *extra, pre, post], capture_output=True, text=True)
    wall = time.monotonic() - start
    output = done.stdout + done.stderr
    usage = re.findall(r"^([\d.]+) ([\d.]+) (\d+)$", output, re.M)
    cpu = float(usage[-1][0]) + float(usage[-1][1]) if usage else wall
    rss = int(usage[-1][2]) // 1024 if usage else 0
    return dict(verdict=verdict(output, done.returncode), wall=round(wall, 2), cpu=round(cpu, 2), rss=rss, output=output)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("alive")
    p.add_argument("out", type=Path)
    p.add_argument("modules", nargs="+", type=Path)
    p.add_argument("--level", default="O3")
    p.add_argument("--inline", action="store_true")
    p.add_argument("--unroll", type=int, default=2)
    p.add_argument("--jobs", type=int, default=12)
    p.add_argument("--only", default="")
    p.add_argument("--leaves", action="store_true", help="only leaves")
    p.add_argument("--extra", default="", help="more arguments of alive-tv")
    p.add_argument("--strip", action="store_true", help="drops `initializes` and `tail` from what `opt` wrote, and no longer checks them")
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    jobs, rows = [], []
    for module in a.modules:
        text = module.read_text()
        if not a.inline:
            text = text.replace("define internal ", "define ")
        pre, post = a.out / f"{module.stem}.pre.ll", a.out / f"{module.stem}.{a.level}.ll"
        pre.write_text(text)
        if a.inline:
            subprocess.run(["opt", "-S", "-passes=cgscc(inline),globaldce", pre, "-o", pre], check=True)
        subprocess.run(["opt", "-S", f"-passes=default<{a.level}>", pre, "-o", post], check=True)
        if a.strip:
            text = re.sub(r"initializes\(\((?:[^()]|\([^()]*\))*\)\) ?", "", post.read_text())
            post.write_text(re.sub(r"\btail call", "call", text))
        shown = subprocess.run(["opt", "-disable-output", "-passes=print<loops>", pre], capture_output=True, text=True, check=True)
        loops = {it.split("'")[1] for it in shown.stderr.split("Loop info for function")[1:] if "Loop at depth" in it}
        before, after = functions(pre.read_text()), functions(post.read_text())
        for name, body in before.items():
            leaf = not {it.strip('"') for it in CALL.findall(body)} & before.keys()
            if not re.search(a.only, name) or (a.leaves and not leaf):
                continue
            row = dict(module=module.stem, name=name, leaf=leaf, loop=name in loops)
            if name not in after:
                print("removed by opt:", module.stem, name)
                continue
            extra = a.extra.split()
            if row["loop"]:
                extra += [f"--src-unroll={a.unroll}", f"--tgt-unroll={a.unroll}"]
            jobs.append((row, (a.alive, str(pre), str(post), name, extra)))
    start = time.monotonic()
    with ThreadPoolExecutor(a.jobs) as pool:
        for (row, _), result in zip(jobs, pool.map(lambda it: check(it[1]), jobs)):
            rows.append(row | result)
    (a.out / "rows.json").write_text(json.dumps(rows, indent=1))
    groups = {}
    for r in rows:
        key = ("leaf" if r["leaf"] else "caller", "loop" if r["loop"] else "-", r["module"])
        groups.setdefault(key, Counter())[r["verdict"]] += 1
    for key, counts in sorted(groups.items()):
        print(*key, dict(counts))
    correct = [r["wall"] for r in rows if r["verdict"] == "correct"]
    print(
        f"elapsed {time.monotonic() - start:.0f}s, wall {sum(r['wall'] for r in rows):.0f}s, cpu {sum(r['cpu'] for r in rows):.0f}s, "
        f"slowest correct {max(correct, default=0)}s, peak {max((r['rss'] for r in rows), default=0)} MiB"
    )


main()
