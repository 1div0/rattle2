# Direct `mir2llvm` FFI trampoline spike

Decided 2026-12-28 on `azure-arm` (`aarch64`, Linux). **No-go for a cutover.**

This time-boxed `slab` spike tested the direct export boundary and an Option B MIR-level wrapper splice. It did not implement a new
Option A core or a backend that synthesizes wrapper MIR from `LoweredUnit`. The result is a cutover no-go because the direct backend
has no complete C or CPython library, and the mandatory validation and latency criteria remain unmet.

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
| Splice `Cache::new`, `allocated`, `push` and `free` wrapper MIR into the joined package with `Program::join`, then translate the four `direct::*` exports | **Passed** the committed `mir2llvm` test `direct_slab_wrappers_over_joined_runtime_translate`. No `.rt` source is generated during this test. The joined package already contains the proven `ffi_runtime` and `ffi_free` MIR, and the spliced bodies lower all four operations. |
| Translate `slab_Cache_new`, `slab_Cache_allocated`, `slab_Cache_push` and `slab_Cache_free` from the existing `slab_c` package | **Passed** the committed `mir2llvm` test `ffi_runtime_monomorphizations_translate_together`. This proves that existing monomorphized `ffi_runtime` MIR can reach LLVM. It does not prove that a backend can synthesize those bodies from `LoweredUnit`. |
| `snek c slab` without a generated binding | **Refused** because `rattle/slab/snek.toml` has no `[c]`. |

The direct `push` and receiver probes show that a naïve direct export can lower target methods once their ordinary argument
descriptions are available. The constructor is refused in that mode because `slab::cache::Cache` is a hidden Rattle object and the
target package has no operation that creates the `Handle<Cache>`. Marking the hidden value as a C handle or pointer cannot supply that
operation.

The Option B MIR splice supplies the missing wrapper body. It includes `Cache::new`, `ffi_runtime::call::handle`, the borrow and
cleanup paths for `allocated` and `push`, and `ffi_free::free`. LLVM translates all four after `Program::join`, so the experiment
shows that joined `ffi_runtime` and `ffi_free` MIR is sufficient once a wrapper body exists. The test copies those bodies from the
existing generated package and renames them at the MIR level. A backend still needs to synthesize equivalent bodies from
`LoweredUnit` without writing `.rt` files, and this spike does not implement that synthesis. No direct CPython wrapper was emitted
after this C boundary probe, so the Python ABI remains tested through the generated path only.

The committed `mir2llvm` test `direct_slab_exports_stop_at_hidden_constructor` records the hand-written direct probes. The companion
monomorphization test records the existing generated package as a reachability control. Together they distinguish translating a wrapper
that already exists from synthesizing one without `.rt` source generation.

Option A would require a new proven type-erased `ffi_runtime` core with storage, drop and vtable operations, plus LLVM trampolines and a
new validation surface. The time-boxed spike did not build that core. Option B has a positive MIR-level feasibility result, while its
source-free wrapper synthesis and CPython entry points remain unimplemented. Neither option is ready for a safe cutover.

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
| `Borrow::begin` and `Near::begin` preconditions | Rattle proves the generated `slab_c` MIR, including its `IsSome` and `IsThere` guards | The Option B splice carries the generated checks, but no independent fault control validates a synthesized wrapper | Generated source counts, the splice test and the TV limits below |
| `end()` and rollback on every error path | Rattle's linear checker checks the generated body. The C glue has 23 explicit `end()` calls | The Option B splice carries the generated cleanup, but no synthesized direct body reached fault injection | Generated source, splice test and the TV limits below |
| Single free and ownership transfer through `free_with` and `Owned` | `ffi_runtime` and `ffi_free` are proven in Rattle. The C glue calls `ffi_free::free` four times | The Option B splice translates `free` over the joined runtime. A source-free synthesizer has not been implemented | Splice test and the monomorphization reachability test |
| Target preconditions, nulls and enum validity | Null, freed-handle and exclusive-use checks are in the generated Rattle glue. The glue proof covers them. `c_export` supplies checks for C slices and enum tags | The naïve direct `allocated` receiver has no `missing()` guard. The Option B splice preserves the generated guard | Generated `missing()` paths, direct receiver module and splice test |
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

- `quest gate bash -euc 'snek-ffi/test.sh slab handles'` passed the `slab` recorded-call replay under AddressSanitizer and the shared
  `boundary_c` and `lent_c` handle-lifetime misuse run. The handle test does not exercise `slab_c`-specific misuse cases.
- `quest gate bash -euc 'snek-ffi/python/test.sh'` passed the full newest, oldest and free-threaded Python suite. The slab replay
  reported `slab agrees: 55 steps and 93 cases`, and `test.py` passed its 20-test run on each supported interpreter mode.

These are tests against Rattle's interpreter and the host runtimes. They do not test a direct library because none was emitted.

## Decision and follow-up boundary

The mandatory Go criteria are not satisfied. Generated C and Python replay, misuse and sanitizer tests pass. The Option B MIR splice
emits `Cache::new`, `allocated`, `push` and `free` over joined `ffi_runtime` and `ffi_free` MIR. A source-free backend has not yet
synthesized those bodies from `LoweredUnit`, no direct CPython extension exists, no direct library latency is measured and no
fault-injected validation covers synthesized linear obligations. The result is **no-go** for cutting over `snek-ffi` and **no
VISION.md revision** from this spike.

No glue was deleted. The current checkout tracks 7,011 lines in `snek-ffi/src/rattle` plus `snek/src/glue.rs`, and 61,727 lines in 27
language glue directories matching the generated C, Python, Kotlin and Node families. A successful future cutover could remove roughly
68,738 lines and those 27 generated directories after a replacement runtime is proven. This PR removes zero lines of glue. The current
m18 consumers therefore retain the generated path and its AnTT surface. A successful cutover could reduce the per-language crate and
function pressure that motivated AnTT's 3,000-function ceiling, but this spike makes no such reduction. A future cutover quest needs
the `LoweredUnit` wrapper synthesizer, direct C and CPython validation and a real direct-versus-generated latency measurement.
