# [S] Capture native stacks and fix CPython 3.15.2 GIL forks_started grandchild exit hang

## Goal

Capture the native C stack of the innermost `forks_started` grandchild hang on CPython 3.15.2 (GIL) reported in [`#786`](https://github.com/kixel-ai/snek/issues/786), identify whether it stems from `waits_py`/CPython 3.15.2 `Py_FinalizeEx`, `faulthandler`, or `tsan.sh`/`test.sh` sanitizer post-fork state, and fix the root cause without weakening hang detection or removing fork-of-fork coverage.

Non-goals: lengthening `LIMIT = 40`, adding retries, removing `forks_started` or fork-of-fork coverage, or merging this investigation into the separate free-threaded CPython 3.15.2t thread-startup stall in [`#437`](https://github.com/kixel-ai/rattle2/issues/437).

## Plan

Decided 2026-12-30 (`/quest-import` triage for [`#786`](https://github.com/kixel-ai/snek/issues/786)):
- ✅ Investigate and fix the CPython 3.15.2 GIL grandchild exit hang separately from `#437` with native-stack diagnostics and bounded `taskset`-pinned repro runs across ASan, TSan, and plain CPython (rejected: folding into `fix-python-abi3t-watchdog.md`, which mixes two distinct Python builds and failure modes; increasing `LIMIT` or retrying, which hides a real deadlock; blindly cancelling `faulthandler` without reproducing, which removes the 20s diagnostic dump).

Verified baseline on `main`:
- Distinct from [`#437`](https://github.com/kixel-ai/rattle2/issues/437) ([`fix-python-abi3t-watchdog.md`](/quest/m9/fix-python-abi3t-watchdog.md), free-threaded `3.15.2t` `Thread.start()` progress), [`#786`](https://github.com/kixel-ai/snek/issues/786) hung in the innermost grandchild fork of `forks_started` on CPython `3.15.2` with a GIL, showing zero Python frames on its main thread after `child()` returned and called `sys.exit(7)` (indicating C teardown in `Py_FinalizeEx`, `faulthandler`, or sanitizer destructors).
- `[tests.snek-ffi-python]` ([`quest.toml:1519-1623`](/quest.toml#L1519-L1623)) runs both [`snek-ffi/python/test.sh`](/snek-ffi/python/test.sh) (ASan `LD_PRELOAD` at `L40-62,109-116`) and [`snek-ffi/python/tsan.sh`](/snek-ffi/python/tsan.sh) (TSan `LD_PRELOAD` at `L56-65`), neither of which labels its run before a timeout dump.
- Prime suspects on `main`:
  1. [`snek-ffi/python/tsan.sh:56-65`](/snek-ffi/python/tsan.sh#L56-L65) runs `tasks.py` on `newest` (`3.15.2` GIL) under TSan `LD_PRELOAD` with `die_after_fork=0` after `asyncio.run(...)` spawns `ThreadPoolExecutor` threads — a classic trigger for TSan internal-lock deadlocks during post-fork process exit.
  2. [`snek-ffi/python/tasks.py:263-343`](/snek-ffi/python/tasks.py#L263-L343) arms `faulthandler.dump_traceback_later(LIMIT / 2, exit=True)` in `forked()` (`L268`) and never cancels it before `sys.exit(7)` (`L271`).
  3. [`rattle/waits_py/src/tasks.rt:26-43,143-149`](/rattle/waits_py/src/tasks.rt#L26-L43) (`STARTED_IN`, lock-free `forked()`, `shutdown()`), [`rattle/waits_py/src/module.rt:16-23`](/rattle/waits_py/src/module.rt#L16-L23) (`dropped()`), and [`snek-ffi/src/python.rs:862-886`](/snek-ffi/src/python.rs#L862-L886) (`_atexit.register(_native._shutdown)`) govern extension teardown in forked children and must be verified against the captured C stack.

Implementation steps:

1. **Run bounded `taskset -c 0` reproduction loops across runtime/sanitizer combinations:**
   - Run bounded loops of `forks_started` pinned to one core with `taskset -c 0` (never load host CPU) separately under [`snek-ffi/python/test.sh`](/snek-ffi/python/test.sh) (ASan), [`snek-ffi/python/tsan.sh`](/snek-ffi/python/tsan.sh) (TSan), and plain unsanitized CPython `3.15.2` (GIL) to isolate whether the hang is TSan-specific, ASan-specific, or reproducible in plain CPython.

2. **Add native-stack watchdog diagnostics and clean fork-tree reaping ([`snek-ffi/python/tasks.py:389-416`](/snek-ffi/python/tasks.py#L389-L416), [`snek-ffi/python/test.sh`](/snek-ffi/python/test.sh), [`snek-ffi/python/tsan.sh`](/snek-ffi/python/tsan.sh)):**
   - Print explicit harness/version/GIL-mode headers from `test.sh` and `tsan.sh` so gate logs unambiguously distinguish ASan vs TSan and Python build.
   - Instrument `alone()` ([`snek-ffi/python/tasks.py:389-393`](/snek-ffi/python/tasks.py#L389-L393)) so when a child process tree stalls past `LIMIT / 2` (or hits `LIMIT = 40`), the parent captures native C stacks (`gdb -batch` when available, plus `/proc/<pid>/task/*/wchan`, `/proc/<pid>/task/*/status`, open fds, and child exit statuses) for the entire descendant process tree before killing and reaping the whole fork tree cleanly.
   - Keep `LIMIT = 40` intact and fail closed so an incomplete or timed-out fork tree can never report pass.

3. **Fix the proven root cause (or park cleanly with diagnostics):**
   - Inspect the captured native stack alongside `waits_py/src/{tasks,module}.rt`, `snek-ffi/src/python.rs:862-886`, `faulthandler` teardown, and `tsan.sh` `die_after_fork=0` behavior, and fix the proven root cause with deterministic fork-of-fork / child-exit / interpreter-shutdown regression coverage.
   - If the hang does not reproduce in bounded `taskset -c 0` runs, land the native-stack diagnostic instrumentation, harness headers, and clean fork-tree reaping, and file a follow-up issue/quest `Waiting` on the next gate capture.

4. **Verification (proven vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs for `waits` / `waits_py` are unchanged unless step 3 requires a `waits_py` fix (in which case re-prove and update `mir/` with `just mir --upload waits_py`).
   - **Tested only:** `snek-ffi/python/test.sh`, `snek-ffi/python/tsan.sh`, bounded `taskset -c 0` `forks_started` loops, watchdog negative test proving native-stack capture + fork-tree cleanup on an induced grandchild stall, and `just ci`.

## Closes

- [Python FFI test forks_started can hang in the fork of a fork](https://github.com/kixel-ai/snek/issues/786)

## Related

- [Find the stall of the free-threaded Python FFI suite](/quest/m9/fix-python-abi3t-watchdog.md) - separate stall in free-threaded CPython 3.15.2t thread startup (`#437`)

## Hosts

- linux - reproduces on `x86_64` Linux under `snek-ffi-python` (`test.sh` and `tsan.sh`)
- x86_64
