#!/usr/bin/env python3
"""Run a command with one exclusively locked Cargo target lane."""

from __future__ import annotations

import fcntl
import os
from pathlib import Path
import subprocess
import sys

LANES = 4


def acquire(pool: Path) -> tuple[int, object]:
    """Take a free lane, or block on a per-process preferred lane."""
    start = os.getpid() % LANES
    order = [(start + offset) % LANES for offset in range(LANES)]
    files = []
    for lane in order:
        lock = (pool / ("lane-" + str(lane) + ".lock")).open("a+")
        files.append(lock)
        try:
            fcntl.flock(lock.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            continue
        for other in files:
            if other is not lock:
                other.close()
        return lane, lock

    lane = order[0]
    lock = files[0]
    fcntl.flock(lock.fileno(), fcntl.LOCK_EX)
    for other in files[1:]:
        other.close()
    return lane, lock


def main() -> int:
    if len(sys.argv) < 2:
        print("usage: " + Path(sys.argv[0]).name + " COMMAND [ARGUMENT...]", file=sys.stderr)
        return 2

    pool = Path(__file__).resolve().parent.parent / ".tmp" / "targets"
    pool.mkdir(parents=True, exist_ok=True)
    lane, lock = acquire(pool)
    try:
        target = pool / ("lane-" + str(lane))
        target.mkdir(exist_ok=True)
        tag = target / "CACHEDIR.TAG"
        if not tag.exists():
            tag.write_text("Signature: 8a477f597d28d172789f06886806bc55\n")
        environment = os.environ.copy()
        environment["CARGO_TARGET_DIR"] = str(target)
        try:
            status = subprocess.run(sys.argv[1:], env=environment, check=False).returncode
            return 128 + -status if status < 0 else status
        except FileNotFoundError as error:
            print("cargo lane: can't run " + repr(error.filename), file=sys.stderr)
            return 127
    finally:
        lock.close()


if __name__ == "__main__":
    raise SystemExit(main())
