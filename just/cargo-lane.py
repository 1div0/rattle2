#!/usr/bin/env python3
"""Run a command with one exclusively locked Cargo target lane."""

from __future__ import annotations

import fcntl
import os
from pathlib import Path
import sys
import time

LANES = 4


def acquire(pool: Path, preferred: int | None) -> tuple[int, object]:
    """Take a free lane, preferring the stable lane for this task."""
    start = preferred if preferred is not None else os.getpid() % LANES
    order = [(start + offset) % LANES for offset in range(LANES)]
    while True:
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
        for lock in files:
            lock.close()
        time.sleep(0.05)


def main() -> int:
    command_start = 1
    preferred = None
    if len(sys.argv) >= 2 and sys.argv[1] == "--lane":
        if len(sys.argv) < 4:
            print("usage: cargo-lane.sh [--lane 0|1|2|3] COMMAND [ARGUMENT...]", file=sys.stderr)
            return 2
        try:
            preferred = int(sys.argv[2])
        except ValueError:
            preferred = -1
        if preferred not in range(LANES):
            print("cargo lane: lane must be 0, 1, 2, or 3", file=sys.stderr)
            return 2
        command_start = 3
    if len(sys.argv) <= command_start:
        print("usage: cargo-lane.sh [--lane 0|1|2|3] COMMAND [ARGUMENT...]", file=sys.stderr)
        return 2

    pool = Path(__file__).resolve().parent.parent / ".tmp" / "targets"
    pool.mkdir(parents=True, exist_ok=True)
    lane, lock = acquire(pool, preferred)
    target = pool / ("lane-" + str(lane))
    target.mkdir(exist_ok=True)
    tag = target / "CACHEDIR.TAG"
    if not tag.exists():
        tag.write_text("Signature: 8a477f597d28d172789f06886806bc55\n")
    environment = os.environ.copy()
    environment["CARGO_TARGET_DIR"] = str(target)
    os.set_inheritable(lock.fileno(), True)
    try:
        os.execvpe(sys.argv[command_start], sys.argv[command_start:], environment)
    except FileNotFoundError as error:
        lock.close()
        print("cargo lane: can't run " + repr(error.filename), file=sys.stderr)
        return 127


if __name__ == "__main__":
    raise SystemExit(main())
