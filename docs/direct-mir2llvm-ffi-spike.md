# Direct `mir2llvm` FFI trampoline spike

Decided 2026-12-28 on `azure-arm` (`aarch64`, Linux). **No-go for a cutover.**

This spike asked whether C and CPython entry points could be emitted directly from a crate's `LoweredUnit` and the already-proven
`ffi_runtime` MIR, without writing and proving `slab_c`, `slab_py` and `slab_pyraw`.

## Direct lowering result

The probe used `mir2llvm::translate` with `rattle/slab`'s package, interface and a hand-built `Binding`.

| Probe | Result |
|---|---|
| Export `slab::cache::impl-Cache::allocated` with `Cache` marked as a handle | **Emitted** `slab_Cache_allocated` in a 1,556-byte LLVM module. This only accepts an already-existing address. |
| Export `slab::cache::impl-Cache::new` with `Cache` marked as a handle | **Refused** because `Cache` has no C representation. The error is `a struct needs repr(C), and nothing else in it`. |
| Export `slab::cache::impl-Cache::new` with `Cache` marked as a pointer | **Refused** because `Cache` is not one address. The error is `it isn't one address, and nothing more`. |
| `snek c slab` without a generated binding | **Refused** because `rattle/slab/snek.toml` has no `[c]`. |

The constructor failure is the cutover blocker. `slab::cache::Cache` is a hidden Rattle object. The current C ABI obtains one through a
generated handle wrapper that allocates an `ffi_runtime::Handle<Cache>`. Direct C export can call methods on a handle supplied by a
caller, but it cannot construct that handle or describe the hidden object from the target MIR alone.

Option A, a monomorphic type-erased `ffi_runtime` core, would need a new proven core with storage, drop and vtable operations, plus
new LLVM trampolines and their own validation surface. Option B, direct generic MIR instantiation, still needs a representation and
ownership operation for each hidden object and every closure supplied by the generated wrappers. Neither option is a small
implementation that this spike can safely cut over.

## Baseline measurements

The existing generated path was measured from a clean Quest worktree. The first run populated the shared build cache, so the times are
reported as observations of this checkout rather than reproducible cold-build limits.

| Operation | Wall time | Output |
|---|---:|---|
| `rattle/snek.sh ffi slab --lang c,python --out .tmp/spike-baseline/ffi` | 11.276 s | C and Python glue, headers and package files |
| `rattle/snek.sh c slab_c --out .tmp/c/slab_c --level 3` | 1.756 s | `libslab_c.so` 81,752 bytes, `libslab_c.a` 94,296 bytes |
| `rattle/snek.sh prove --check rattle/slab_c rattle/slab_py` | 24.521 s | 6 proof steps ran and 63 were reused |

The generated C glue has 11 `.rt` files and 1,213 `.rt` lines. The generated Python glue has 13 `.rt` files and 1,678 `.rt` lines.
The C source contains 12 `begin()` calls, 23 `end()` calls, 24 `call::take` calls, 3 closure-based lends and 22 `is_none()` guards.
The Python source contains 6 `begin()` calls, 28 `end()` calls, 4 `call::take` calls, 36 closure bodies and 0 textual `is_none()` guards.

There is no direct shared library to benchmark. The only direct module emitted in the probe contains one existing receiver method,
so comparing its latency or size with the complete generated library would be misleading. The required runtime latency criterion is
therefore **unmeasured and not met**.

## Obligation inventory

| Obligation | Existing generated path | Direct path in this spike | Evidence |
|---|---|---|---|
| `Borrow::begin` and `Near::begin` preconditions | Rattle proves the `slab_c` MIR, including its `IsSome` and `IsThere` guards | No direct constructor or borrow wrapper was emitted | The generated C counts above and the constructor refusal |
| `end()` and rollback on every error path | Rattle's linear checker checks the generated body. The C source has 23 explicit `end()` calls | No trampoline body exists for TV to pair with MIR | The generated source and TV control below |
| Single free and ownership transfer through `free_with` and `Owned` | `ffi_runtime` and `ffi_free` are proven in Rattle. C glue calls `ffi_free::free` four times | No `Handle<T>` can be made for the hidden `Cache` constructor | The direct constructor refusal |
| Target preconditions, nulls and enum validity | The C exporter emits checks, and the target crate is translated from proven MIR | A receiver method can be emitted, but the object constructor is refused | The successful receiver probe and failed constructor probe |
| CPython refcounts, exceptions and callback behavior | `slab_py` is conditional on its 66 foreign-code axioms and its runtime suites are tested | No direct CPython extension was emitted | `rattle/snek.sh prove --check` and the Python replay below |

Rattle's proofs cover the MIR of `slab`, `ffi_runtime`, `ffi_free` and the generated C glue. `slab_py` is conditional on its 66
`imports.axioms` contracts. Translation from MIR through `mir2llvm`, LLVM optimization and the C and Python callers is tested. This
spike makes no proof claim about LLVM lowering, a direct trampoline that was never emitted, or CPython's ABI.

## Translation-validation control

`mir2llvm-tv` validates functions that have a corresponding MIR item. The new
`an_untracked_public_trampoline_is_rejected` control appends an externally callable `slab_c_trampoline` to an otherwise valid module.
The TV walk fails it with `anyone can call it, and it isn't an export`. This is the negative control for a missing `Borrow::begin`,
`end()` or `free_with` operation in a direct trampoline. Such a body has no MIR item for TV to check, so the safe choices are to reject
it or to model and prove the trampoline in Rattle. The test passed with
`just tv-unit an_untracked_public_trampoline_is_rejected`.

The existing TV controls also catch arithmetic, layout, aliasing, memory-access and trap mutations in emitted LLVM. Those controls do
not establish a linear-cleanup theorem for a function outside the MIR input.

## Runtime suites

The existing generated libraries passed both slab suites.

- `quest gate bash -euc 'snek-ffi/test.sh slab'` passed the C replay, misuse and AddressSanitizer run.
- `quest gate bash -euc 'snek-ffi/python/test.sh slab'` passed with `slab agrees: 55 steps and 93 cases`.

These are tests against Rattle's interpreter and the host runtimes. They do not test a direct library because none was emitted.

## Decision and follow-up boundary

The mandatory Go criteria are not satisfied. The generated C and Python suites pass, while the direct path cannot construct the first
hidden handle, has no direct library latency measurement and cannot have its extra trampoline bodies validated by TV without adding a
MIR model. The result is **no-go** for cutting over `snek-ffi` and **no VISION.md revision** from this spike.

No glue was deleted. In this checkout `snek-ffi/src/rattle` and `snek/src/glue.rs` total 7,011 lines, and the tracked language glue
folders total 22 directories and 55,864 lines across their manifests, Rattle, proofs and axioms. The spike's estimated deletion is
zero. A future cutover quest needs a separately proven type-erased `ffi_runtime` core or an explicit Rattle MIR representation for
each trampoline, followed by C and CPython validation and a real direct-versus-generated latency measurement.
