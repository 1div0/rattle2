# Direct `mir2llvm` FFI trampoline spike

Decided 2026-12-28 on `azure-arm` (`aarch64`, Linux). **No-go for a cutover.**

This time-boxed `slab` spike tested the direct export boundary and the MIR that an Option B backend would need to consume. It did not
implement a new Option A core or a backend that synthesizes wrapper MIR. The result is a cutover no-go because the first hidden handle
still requires generated wrapper code, the direct path has no complete C or CPython library, and the mandatory validation and latency
criteria remain unmet.

## Direct lowering result

The hand-written probe used `mir2llvm::translate` with `rattle/slab`'s package and interface. Its binding was deliberately small. The
export map named the requested symbol, `handles` contained `slab::cache::Cache`, and the `push` case described
`slab::arena::GroupId` as `[u64; 2]`. `Facts::ALL` and the host target were enabled.

| Probe | Result |
|---|---|
| Export `slab::cache::impl-Cache::allocated` with `Cache` marked as a handle | **Emitted** a 1,556-byte LLVM module with `slab_Cache_allocated`. This accepts an existing address only. |
| Export `slab::cache::impl-Cache::push` with `Cache` marked as a handle and `GroupId` as `[u64; 2]` | **Emitted** a 273,185-byte LLVM module. The slice borrow is lowered, but no handle allocation or lifetime guard is added. |
| Export `slab::cache::impl-Cache::new` with `Cache` marked as a handle | **Refused** because `Cache` has no C representation. The error is `a struct needs repr(C), and nothing else in it`. |
| Export `slab::cache::impl-Cache::new` with `Cache` marked as a pointer | **Refused** because `Cache` is not one address. The error is `it isn't one address, and nothing more`. |
| Translate `slab_Cache_new`, `slab_Cache_allocated`, `slab_Cache_push` and `slab_Cache_free` from the existing `slab_c` package | **Passed** the committed `mir2llvm` test `ffi_runtime_monomorphizations_translate_together`. This proves that existing monomorphized `ffi_runtime` MIR can reach LLVM. It does not prove that a backend can synthesize those bodies from `LoweredUnit`. |
| `snek c slab` without a generated binding | **Refused** because `rattle/slab/snek.toml` has no `[c]`. |

The direct `push` and receiver probes show that Option B can lower target methods once their ordinary argument descriptions are available.
The constructor is the cutover blocker. `slab::cache::Cache` is a hidden Rattle object. The generated C ABI constructs it with
`slab::cache::Cache::new`, wraps it with `ffi_runtime::call::handle`, and later releases it through `ffi_free::free`. Those
monomorphizations live in `slab_c`'s generated MIR. The direct target package has no operation that creates the `Handle<Cache>`, and
marking the hidden value as a C handle or pointer cannot supply that operation.

The committed `mir2llvm` test `direct_slab_exports_stop_at_hidden_constructor` records the hand-written direct probes. The companion
monomorphization test records the existing generated package as a reachability control. Together they distinguish translating a wrapper
that already exists from synthesizing one without `.rt` source generation.

Option A would require a new proven type-erased `ffi_runtime` core with storage, drop and vtable operations, plus LLVM trampolines and a
new validation surface. The time-boxed spike did not build that core because Option B reached the same missing constructor operation
first. Neither option is ready for a safe cutover.

## Baseline measurements

The existing generated path was measured from a clean Quest worktree. The first run populated the shared build cache. The repeat below
is a warm-cache observation, so it is a baseline measurement rather than an edit-to-library cost. Times include wall, user and system
CPU seconds.

| Operation | First observed wall | Warm wall / user / system | Output |
|---|---:|---:|---|
| `rattle/snek.sh ffi slab --lang c,python` | 11.276 s | 0.472 / 0.275 / 0.084 s | C and Python glue, headers and package files |
| `rattle/snek.sh c slab_c --level 3` | 1.756 s | 2.040 / 1.814 / 0.206 s | `libslab_c.so` 81,752 bytes, `libslab_c.a` 94,296 bytes |
| `rattle/snek.sh prove --check rattle/slab_c rattle/slab_py` | 24.521 s | 0.953 / 0.801 / 0.332 s | 6 proof steps ran and 63 were reused on the first run |

No one-line source edit was made before the timed repeat. A direct edit-to-shared-library measurement is therefore unavailable and the
5x build criterion is unmet.

The generated C glue has 11 `.rt` files and 1,213 `.rt` lines. It contains 12 `begin()` calls, 23 `end()` calls, 24 `call::take`
calls, 3 closure-based lends and 22 `is_none()` guards. The generated Python glue has 13 `.rt` files and 1,678 `.rt` lines. It
contains 4 real `begin()` calls, 27 real `end()` calls, 4 `call::take` calls and 36 closure bodies. Text in error messages is
excluded from those call counts.

The direct probe emitted no complete shared library, so direct runtime call latency has no measurement. A size or latency comparison
against the complete generated library would be misleading. The 5% runtime criterion is unmet.

## Obligation inventory

| Obligation | Existing generated path | Direct path in this spike | Evidence |
|---|---|---|---|
| `Borrow::begin` and `Near::begin` preconditions | Rattle proves the generated `slab_c` MIR, including its `IsSome` and `IsThere` guards | No direct constructor or borrow wrapper was synthesized | Generated source counts and the constructor refusal |
| `end()` and rollback on every error path | Rattle's linear checker checks the generated body. The C glue has 23 explicit `end()` calls | No direct trampoline body exists for a proof or fault injection | Generated source and the limits of the TV control below |
| Single free and ownership transfer through `free_with` and `Owned` | `ffi_runtime` and `ffi_free` are proven in Rattle. The C glue calls `ffi_free::free` four times | The direct target package has no `Handle<Cache>` constructor or direct free wrapper | Constructor refusal and the monomorphization reachability test |
| Target preconditions, nulls and enum validity | Null, freed-handle and exclusive-use checks are in the generated Rattle glue. The glue proof covers them. `c_export` supplies checks for C slices and enum tags | The direct `allocated` receiver has no `missing()` guard. A null handle can reach Rattle code that takes `&Cache` | Generated `missing()` paths and the direct receiver module |
| Callback, CPython refcount and exception behavior | `slab_py` is conditional on its 66 foreign-code axioms and its runtime suites are tested | No direct CPython extension was emitted | Conditional proof output and the Python suites below |

Rattle proves the MIR of `slab`, `ffi_runtime`, `ffi_free` and generated `slab_c`. `slab_py` is conditional on its 66 foreign-code
axioms. MIR to LLVM lowering, LLVM optimization and the C and Python callers are tested. This spike makes no proof claim about a direct
trampoline that was not emitted or about CPython's ABI.

## Translation validation

`mir2llvm-tv` validates functions that have a corresponding MIR item. The new
`an_untracked_public_trampoline_is_rejected` control appends an externally callable `slab_c_trampoline` to an otherwise valid module.
TV rejects it with `anyone can call it, and it isn't an export`. This control establishes fail-closed handling for an unlisted public
function. It does not inject or distinguish a missing `Borrow::begin`, a dropped `end()` or an omitted `free_with` operation. No direct
C trampoline in this spike reached the point where those obligations could receive fault-injected controls.

The existing TV controls still catch arithmetic, layout, aliasing, memory-access and trap mutations in emitted LLVM. They do not
establish a linear-cleanup theorem for a function outside the MIR input.

## Runtime suites

The existing generated libraries passed the replay, misuse and sanitizer suites.

- `quest gate bash -euc 'snek-ffi/test.sh slab handles'` passed the C replay and handle-lifetime misuse run under AddressSanitizer.
- `quest gate bash -euc 'snek-ffi/python/test.sh'` passed the full newest, oldest and free-threaded Python suite. The slab replay
  reported `slab agrees: 55 steps and 93 cases`, and `test.py` passed its 20-test run on each supported interpreter mode.

These are tests against Rattle's interpreter and the host runtimes. They do not test a direct library because none was emitted.

## Decision and follow-up boundary

The mandatory Go criteria are not satisfied. Generated C and Python replay, misuse and sanitizer tests pass. Direct lowering can consume
existing monomorphized `ffi_runtime` MIR and can emit a receiver method, while it cannot construct the first hidden handle from the
crate's target MIR. The direct path has no complete library, no direct latency measurement and no fault-injected validation of its
linear obligations. The result is **no-go** for cutting over `snek-ffi` and **no VISION.md revision** from this spike.

No glue was deleted. The current checkout tracks 7,011 lines in `snek-ffi/src/rattle` plus `snek/src/glue.rs`, and 61,727 lines in 27
language glue directories matching the generated C, Python, Kotlin and Node families. A successful future cutover could remove roughly
68,738 lines and those 27 generated directories after a replacement runtime is proven. This PR removes zero lines of glue. The current
m18 consumers therefore retain the generated path and its AnTT surface. A future cutover quest needs a proven type-erased
`ffi_runtime` core or an explicit MIR representation for each trampoline, followed by C and CPython validation and a real
direct-versus-generated latency measurement.
