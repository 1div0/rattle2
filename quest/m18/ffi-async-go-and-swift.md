# [S] Async Go and Swift bindings with cancellation in snek ffi

## Goal

Extend `snek-ffi`'s Go (`snek-ffi/src/go.rs`) and Swift (`snek-ffi/src/swift.rs`) bindings — both of which wrap the C header emitted by [`/quest/m18/ffi-async-runtime-and-c-cpp.md`](/quest/m18/ffi-async-runtime-and-c-cpp.md) — with async task handles and cancellation matching `moq-ffi`'s contract:

- **Go:** `context.Context` cancellation destroys any racing completed result or error and returns `context.Canceled`, and racing `Close` returns `ErrClosed` instead of panicking.
- **Swift:** `async throws` methods bridge structured Swift task cancellation (`withTaskCancellationHandler`) to the native task handle without leaking continuations or handles.

Non-goals: modifying [`rattle/ffi_runtime`](/rattle/ffi_runtime)'s core task state machine or C/C++ ABI (owned by [`/quest/m18/ffi-async-runtime-and-c-cpp.md`](/quest/m18/ffi-async-runtime-and-c-cpp.md)), or Python/Kotlin/Node async bindings (tracked in parallel sibling quests in `quest/m18/`).

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`): ✅ split Go + Swift async bindings into their own parallel `[S]` quest gated on [`/quest/m18/ffi-async-runtime-and-c-cpp.md`](/quest/m18/ffi-async-runtime-and-c-cpp.md) and [`/quest/m13/spike-direct-mir2llvm-ffi.md`](/quest/m13/spike-direct-mir2llvm-ffi.md) (rejected: bundling Go/Swift with Python/Kotlin/Node in one `[L]` quest).

1. **Go async & `Close` race semantics (`snek-ffi/src/go.rs`):**
   - Generate `context.Context`-taking Go wrappers over the C async task handles and callback trampoline (`cgo`), cancelling the native task handle when `ctx.Done()` fires.
   - Ensure racing `Close` on a handle returns `ErrClosed` rather than panicking, and when a call is cancelled concurrently with completion, destroy the completed result or error cleanly and return `context.Canceled`.

2. **Swift `async throws` & structured cancellation (`snek-ffi/src/swift.rs`):**
   - Generate `async throws` Swift methods backed by `withTaskCancellationHandler` + checked continuation over the C async task handle and callback-once trampoline, guaranteeing the continuation resumes exactly once and the native task handle is cancelled/released on Swift task cancellation.

3. **Verification (proven vs tested):**
   - **Proven:** 64-bit Rattle MIR of `rattle/ffi_runtime`'s task state machine (already proved by [`/quest/m18/ffi-async-runtime-and-c-cpp.md`](/quest/m18/ffi-async-runtime-and-c-cpp.md)).
   - **Tested only:** Go concurrent cancel-vs-complete and racing-`Close` tests under `go test -race` + ASan on Linux, Swift `async throws` cancellation/race tests on macOS, and `just ci`.

## Required

- [Add proven async task runtime and C/C++ async handles in snek ffi](/quest/m18/ffi-async-runtime-and-c-cpp.md) - provides the C async task handle ABI, `set_dispatcher`, and proven callback-once cancellation semantics
- [Spike direct mir2llvm FFI trampolines over pre-proved ffi_runtime](/quest/m13/spike-direct-mir2llvm-ffi.md) - settles the FFI trampoline/glue architecture before expanding language bindings

## Related

- [Async Python asyncio bindings and post-fork safety in snek ffi](/quest/m18/ffi-async-python-and-fork.md) - parallel sibling `m18` async quest
- [Async Kotlin coroutines and Node Promise bindings in snek ffi](/quest/m18/ffi-async-kotlin-and-node.md) - parallel sibling `m18` async quest
- [Replace 0.23 rust2-wasm and rust2-ffi plans with rattle2](https://github.com/moq-dev/moq/issues/13782) - downstream `moq-ffi` cutover

## Hosts

- linux - runs Go `-race` and ASan async suites
- macos - runs Swift `async throws` cancellation suites
