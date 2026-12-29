# Direct `mir2llvm` FFI trampoline spike

Decided 2026-12-28 on `azure-arm` (`aarch64`, Linux). **No-go for a cutover.**

This iteration tests the recommended separate-package wrapper synthesizer. The test joins the
`slab` target, standalone `ffi_runtime` MIR, standalone `ffi_free` MIR and standalone direct
wrapper MIR. It does not load the `slab_c` package. The join translates four direct exports, but
the direct C library, direct CPython entry points and the required runtime latency comparison do
not exist yet.

## Separate-package synthesis

`mir2llvm/tests/translate.rs` loads the proven `rattle/slab` package with `proof::package`. It
then parses these committed standalone fixtures from `mir2llvm/tests/programs`.

- `direct_ffi_runtime.mir` contains the `ffi_runtime` items needed by the wrappers.
- `direct_ffi_free.mir` contains the `ffi_free` items needed by ownership cleanup.
- `direct_slab_wrappers.mir` contains the four wrapper bodies and their direct ABI types.

The test asserts that every fixture is free of `slab_c::`, parses each top-level MIR item, and
joins each resulting `Program` with `Program::join`. It requests these exports from the joined
program.

- `direct::slab_Cache_new`
- `direct::slab_Cache_allocated`
- `direct::slab_Cache_push`
- `direct::slab_Cache_free`

The test never reads `rattle/slab_c`, its package JSON or its generated wrapper MIR. It also does
not generate `.rt` files. The fixtures are test-only synthesizer output. They are not Rattle proof
artifacts and have no independent `rpkg.sha256` attestations. `mir2llvm` translation of the joined
program and the presence of all four LLVM exports are tested.

## Direct lowering result

The original hand-written probe used `mir2llvm::translate` with `rattle/slab`'s package and
interface. Its binding was deliberately small. The export map named the requested symbol,
`handles` contained `slab::cache::Cache`, and the `push` case described `slab::arena::GroupId` as
`[u64; 2]`. `Facts::ALL` and the host target were enabled.

| Probe | Result |
|---|---|
| Export `slab::cache::impl-Cache::allocated` with `Cache` marked as a handle | **Emitted** a 1,556-byte LLVM module with `slab_Cache_allocated`. This accepts an existing address only. |
| Export `slab::cache::impl-Cache::push` with `Cache` marked as a handle and `GroupId` as `[u64; 2]` | **Emitted** a 273,185-byte LLVM module. The slice borrow is lowered, but no handle allocation or lifetime guard is added. |
| Export `slab::cache::impl-Cache::new` with `Cache` marked as a handle | **Refused** because `Cache` has no C representation. The error is `a struct needs repr(C), and nothing else in it`. |
| Export `slab::cache::impl-Cache::new` with `Cache` marked as a pointer | **Refused** because `Cache` is not one address. The error is `it isn't one address, and nothing more`. |
| Join the target with standalone `ffi_runtime`, `ffi_free` and direct wrapper fixtures, then translate the four `direct::*` exports | **Passed** the committed `mir2llvm` test `direct_slab_synthesizer_joins_only_target_and_runtime`. The test has no `slab_c::` input and generates no `.rt` source. |
| Translate `slab_Cache_new`, `slab_Cache_allocated`, `slab_Cache_push` and `slab_Cache_free` from the existing `slab_c` package | **Passed** the committed `mir2llvm` test `ffi_runtime_monomorphizations_translate_together`. This is a generated-path reachability control, not evidence that the synthesizer reads `slab_c`. |
| `snek c slab` without a generated binding | **Refused** because `rattle/slab/snek.toml` has no `[c]`. |

The direct `push` and receiver probes show that a naïve direct export can lower target methods once
their ordinary argument descriptions are available. The constructor is refused in that mode because
`slab::cache::Cache` is a hidden Rattle object and the target package has no operation that creates
the `Handle<Cache>`. Marking the hidden value as a C handle or pointer cannot supply that operation.

The separate-package wrapper fixture supplies the missing body. It includes `Cache::new`,
`ffi_runtime::call::handle`, the borrow and cleanup paths for `allocated` and `push`, and
`ffi_free::free`. LLVM translates all four after `Program::join`, so this experiment shows that
standalone `ffi_runtime` and `ffi_free` MIR is sufficient once wrapper MIR is available. It does
not show that a future backend can derive equivalent bodies from `LoweredUnit`, and it does not
emit a direct CPython wrapper.

Option A would require a new proven type-erased `ffi_runtime` core with storage, drop and vtable
operations, plus LLVM trampolines and a new validation surface. The time-boxed spike did not build
that core. Option B now has a positive separate-package MIR composition result. Source-free
`LoweredUnit` synthesis, direct C and CPython validation and runtime parity remain incomplete.
Neither option is ready for a safe cutover.

## Measurements

The direct and generated translation tests were timed three times on warm caches on the same
`azure-arm` checkout. These are outer wall times for the Rust test process and translation. They
are not C-call latency measurements.

| Test | Median warm wall time | Output |
|---|---:|---|
| Generated `ffi_runtime_monomorphizations_translate_together` | 0.304 s | Existing generated `slab_c` package translated |
| Separate-package `direct_slab_synthesizer_joins_only_target_and_runtime` | 0.385 s | Target plus standalone runtime, free and wrapper fixtures translated |

The direct test is about 27% slower in this measurement. It does not produce a complete shared
library, so direct runtime-call latency cannot be measured. The mandatory 5% runtime criterion is
therefore unmet. The timing is a translation-test observation and should not be used as a claim
about deployed call performance.

For the generated baseline, the earlier clean-worktree measurements were as follows. The first run
populated the shared build cache. The repeat was warm-cache and did not include a one-line source
edit.

| Operation | First observed wall | Warm wall / user / system | Output |
|---|---:|---:|---|
| `rattle/snek.sh ffi slab --lang c,python` | 11.276 s | 0.472 / 0.275 / 0.084 s | C and Python glue, headers and package files |
| `rattle/snek.sh c slab_c --level 3` | 1.756 s | 2.040 / 1.814 / 0.206 s | `libslab_c.so` 81,752 bytes, `libslab_c.a` 94,296 bytes |
| `rattle/snek.sh prove --check rattle/slab_c rattle/slab_py` | 24.521 s | 0.953 / 0.801 / 0.332 s | 6 proof steps ran and 63 were reused on the first run |

The generated C glue has 11 `.rt` files and 1,213 `.rt` lines. It contains 12 `begin()` calls,
23 `end()` calls, 24 `call::take` calls, 3 closure-based lends and 22 `is_none()` guards. The
generated Python glue has 13 `.rt` files and 1,678 `.rt` lines. It contains 4 real `begin()` calls,
27 real `end()` calls, 4 `call::take` calls and 36 closure bodies. Text in error messages is
excluded from those counts.

## What is proven and what is tested

Rattle proves the MIR of `slab`, `ffi_runtime`, `ffi_free` and generated `slab_c`. `slab_py` is
conditional on its 66 foreign-code axioms. The three `direct_*.mir` files are test fixtures and
are not proof-attested packages.

MIR to LLVM lowering, LLVM optimization and the C and Python callers are tested. The joined direct
program is translated and its four exports are checked, but it has no Rattle proof claim. This
spike makes no proof claim about a direct trampoline that was not emitted or about CPython's ABI.

## Obligation inventory

| Obligation | Existing generated path | Separate-package direct path | Evidence and limit |
|---|---|---|---|
| `Borrow::begin` and `Near::begin` preconditions | Rattle proves generated `slab_c` MIR, including its `IsSome` and `IsThere` guards | The wrapper fixture carries the generated checks | Fixture join and translation are tested. There is no independent fault control for synthesized code. |
| `end()` and rollback on every error path | Rattle's linear checker checks generated bodies. The C glue has 23 explicit `end()` calls | The wrapper fixture carries generated cleanup | No synthesized-body fault injection was run. |
| Single free and ownership transfer through `free_with` and `Owned` | Rattle proves `ffi_runtime` and `ffi_free`. The C glue calls `ffi_free::free` four times | The joined fixture translates `free` over standalone `ffi_free` MIR | The fixture is not a proof package and has no runtime library. |
| Target preconditions, nulls and enum validity | Generated Rattle glue and `c_export` supply the checks, and Rattle proves the generated MIR | The wrapper fixture preserves the generated guard paths | Translation is tested. Direct C misuse cases are absent. |
| Callback, CPython refcount and exception behavior | `slab_py` is conditional on its 66 foreign-code axioms and its runtime suites are tested | No direct CPython extension was emitted | No direct CPython ABI test exists. |

## Translation validation

`mir2llvm-tv` validates functions that have a corresponding MIR item. The
`an_untracked_public_trampoline_is_rejected` control appends an externally callable
`slab_c_trampoline` to an otherwise valid module. TV rejects it with
`anyone can call it, and it isn't an export`. This establishes fail-closed handling for an
unlisted public function. It does not inject or distinguish a missing `Borrow::begin`, a dropped
`end()` or an omitted `free_with` operation. No direct C trampoline in this spike reached the point
where those obligations could receive fault-injected controls.

The existing TV controls still catch arithmetic, layout, aliasing, memory-access and trap mutations
in emitted LLVM. They do not establish a linear-cleanup theorem for a function outside the MIR
input.

## Runtime suites

The existing generated libraries passed the replay, misuse and sanitizer suites.

- `quest gate bash -euc 'snek-ffi/test.sh slab handles'` passed the `slab` recorded-call replay under AddressSanitizer and the shared `boundary_c` and `lent_c` handle-lifetime misuse run. The handle test does not exercise `slab_c`-specific misuse cases.
- `quest gate bash -euc 'snek-ffi/python/test.sh'` passed the full newest, oldest and free-threaded Python suite. The slab replay reported `slab agrees: 55 steps and 93 cases`, and `test.py` passed its 20-test run on each supported interpreter mode.

These are tests against Rattle's interpreter and the host runtimes. They do not test a direct library
because none was emitted.

## Decision and follow-up boundary

The mandatory Go criteria are not satisfied. Generated C and Python replay, misuse and sanitizer
tests pass. The separate-package test joins `slab`, `ffi_runtime`, `ffi_free` and direct wrapper MIR
without loading `slab_c`, then translates `Cache::new`, `allocated`, `push` and `free`. A source-free
backend has not yet synthesized those bodies from `LoweredUnit`, no direct CPython extension exists,
no direct library runtime latency is measured and no fault-injected validation covers synthesized
linear obligations. The result is **no-go** for cutting over `snek-ffi` and **no VISION.md revision**
from this spike.

No glue was deleted. The current checkout tracks 7,011 lines in `snek-ffi/src/rattle` plus
`snek/src/glue.rs`, and 61,727 lines in 27 language glue directories matching the generated C,
Python, Kotlin and Node families. A successful future cutover could remove roughly 68,738 lines and
those 27 generated directories after a replacement runtime is proven. This spike removes zero lines
of glue. The current m18 consumers retain the generated path and its AnTT surface. A future cutover
quest needs the `LoweredUnit` wrapper synthesizer, direct C and CPython validation, direct runtime
latency and fault-injected linear-obligation checks.
