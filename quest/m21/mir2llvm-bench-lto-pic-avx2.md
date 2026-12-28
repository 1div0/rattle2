# [S] Attribute mir2llvm runtime gaps, optimize linked runtime.c, drop standalone PIC, and diagnose h264_transform AVX2

## Goal

Separate C-ABI benchmark overhead from real [`mir2llvm`](/mir2llvm) codegen and allocation gaps with pinned benchmark attribution, run post-link optimization over bitcode-linked `runtime.c` (preserving `fallible_allocations` by keeping both `allockind`/`alloc-family` omitted and `runtime.c`'s underlying allocator calls opaque to LLVM), drop unconditional `-relocation-model=pic` on standalone hosted executables with matching link flags, and diagnose (and fix if in `mir2llvm`) the 48% `x86-64-v3` slowdown on `h264_transform` — gating each intervention individually with [`mir2llvm-tv`](/mir2llvm-tv), `just llvm-bench` (`x86-64` and `aarch64`), and `just llvm-web` + `.wasm` code size (`wasm32`).

Non-goals: ThinLTO across multi-CGU builds or opt-in fast allocators (`mimalloc`/`library/heap`) (owned by [`/quest/m21/mir2llvm-thinlto-and-hosted-allocator.md`](/quest/m21/mir2llvm-thinlto-and-hosted-allocator.md)), consuming `kixel-ai/rattle` MIR optimization metadata (owned by [`/quest/m21/mir2llvm-consume-mir-opt-metadata.md`](/quest/m21/mir2llvm-consume-mir-opt-metadata.md)), adding `allockind`/`alloc-family` to allocator declarations, or exposing PGO knobs.

## Plan

Decided 2026-12-28 (maintainer):
- ✅ Split [#595](https://github.com/kixel-ai/rattle2/issues/595) into three independently landable quests starting with measurement attribution, post-link `runtime.c` optimization, standalone non-PIC, and `h264_transform` AVX2 diagnosis (rejected: bundling all 5 interventions into one `[XL]` quest; planning only Quest 1 and leaving #595 without follow-up quests).
- ✅ Never add `allockind`/`alloc-family` (soundness): [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs#L154-L183) already emits `noalias`, `allocalign`, and `allocsize(0)` and intentionally omits `allockind`/`alloc-family` because LLVM uses `allockind` to optimize away unused allocations as succeeding, breaking `fallible_allocations` (rejected: adding `allockind`/`alloc-family`).
- ✅ Keep proven MIR claims strictly distinct from translation-validated (`mir2llvm-tv`) and tested LLVM performance/codegen claims, landing each intervention individually with pinned measurement and cross-target regression checks (`x86-64`, `aarch64`, `wasm32`).

Steps (land and measure each intervention one at a time):

1. **Pin and extend benchmark attribution in [`mir2llvm/bench/bench.py`](/mir2llvm/bench/bench.py):**
   - Today [`mir2llvm/bench/bench.py`](/mir2llvm/bench/bench.py#L99-L106) and [`mir2llvm/bench/bench.py`](/mir2llvm/bench/bench.py#L182-L238) compile `mir2llvm` with `-relocation-model=pic`, link a separate `-fPIC` `runtime.o`, and call every function across C FFI, whereas `with_rattle` ([`mir2llvm/bench/bench.py`](/mir2llvm/bench/bench.py#L153-L164)) builds one whole-program inlined binary. Per [`docs/mir2llvm.md`](/docs/mir2llvm.md#what-it-builds) (lines 146–194), calling through C alone adds 28%–45% on `varint` (line 192).
   - Add a whole-program hosted `mir2llvm` variant to `bench.py` running the same `bench_<crate>` Rattle harness as Rattle `-O3` alongside the existing C-FFI variant, so C-ABI crossing overhead is measured separately from codegen, allocation, memory traffic, and startup.
   - Record pinned run metadata in `bench.py`'s output JSON/header: git commit, pinned `rattle` commit from `snek.toml`, LLVM version, exact `opt`/`llc`/`clang` flags, CPU/OS, and SHA-256 hashes of benchmark inputs.

2. **Post-link optimization over bitcode-linked `runtime.c` (preserving `fallible_allocations` soundness):**
   - [`mir2llvm/src/library.rs`](/mir2llvm/src/library.rs#L125-L176) already compiles `runtime.c` with `-emit-llvm` (line 158) and links it with `llvm-link` (line 164), but runs `opt -passes=default<O{level}>` *before* `llvm-link` (lines 125–134) and only `internalize,globaldce` afterward (lines 166–170). Hosted builds ([`mir2llvm/examples/hosted.rs`](/mir2llvm/examples/hosted.rs#L60-L87), [`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L364-L396)) compile `runtime.c` as a separate `.o`.
   - **Soundness and attribute requirements for inlining `runtime.c`:** omitting `allockind`/`alloc-family` on `@mir2llvm_allocate*` in [`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs#L154-L183) is necessary but **not sufficient** once `runtime.c` bitcode is inlined:
     - On the hosted path, [`mir2llvm/src/tools.rs`](/mir2llvm/src/tools.rs#L56-L61) invokes host `clang` without `-ffreestanding`, so `malloc`/`calloc`/`realloc` at [`mir2llvm/src/runtime.c`](/mir2llvm/src/runtime.c#L51) remain recognized LLVM allocator builtins — inlining `mir2llvm_allocate` lets LLVM fold null checks and delete unused huge allocations as `Ok`, breaking `fallible_allocations`.
     - On the library path, [`mir2llvm/src/tools.rs`](/mir2llvm/src/tools.rs#L64-L70) passes `-ffreestanding`, which attaches `"no-builtins"` to `runtime.bc` functions; LLVM's inliner refuses to inline `"no-builtins"` callees into callers whose `attributes #0` ([`mir2llvm/src/emit.rs`](/mir2llvm/src/emit.rs#L306)) lack it, so post-link optimization would silently do nothing unless attributes match.
     - Therefore: compile `runtime.c` bitcode with `-fno-builtin-malloc -fno-builtin-calloc -fno-builtin-realloc -fno-builtin-free` (or explicit `nobuiltin` on those libc allocator calls) and reconcile function attributes between `runtime.bc` and `emit.rs` `attributes #0` — or keep the underlying libc allocation helper `noinline` while allowing LLVM to inline only the safe wrapper fast path (`is_plain`/alignment checks and `mir2llvm_compare_bytes`). Limit expected gains to what preserves `fallible_allocations` without ever eliding an allocation.
   - Run post-link optimization across the `llvm-link`ed bitcode (`module*.ll` + `runtime.bc`) at `level > 0` in `library.rs` and single-unit hosted builds. Update `check_tools_with_path` in [`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L186-L215) (plus its missing-tools error test) and [`docs/proving.md`](/docs/proving.md#in-another-repository) to require and document `llvm-link` alongside `clang`, `opt`, and `llc`.
   - Add an explicit regression test on **both** the library and hosted paths verifying that an unused huge allocation under `-O3` post-link optimization still fails with `NULL`/error rather than being folded away as `Ok`.

3. **Drop unconditional PIC for standalone hosted executables (with matching link flags):**
   - [`mir2llvm/src/tools.rs`](/mir2llvm/src/tools.rs#L101-L108) unconditionally passes `-relocation-model=pic` in `tools::llc` (and `bench.py:104` does the same), while Linux `clang` and `rustc` link PIE by default and [`snek/src/hosted_llvm.rs`](/snek/src/hosted_llvm.rs#L387-L396) passes no `-no-pie`. Changing only `llc` to static relocation would fail at link time on `x86-64` Linux.
   - Keep `pic` for shared libraries (`lib*.so`, `*.dylib`, `*.dll`). For standalone hosted executables and hosted benchmarks, pair the relocation model with matching linker flags: either emit `dso_local` with `-relocation-model=pie` (and `-fPIE` for C sources, removing GOT/PLT symbol interposition while staying PIE-linkable under default `clang`/`rustc` on both Linux and macOS), or use `-relocation-model=static` paired explicitly with `-no-pie` (and `-Crelocation-model=static` in `bench.py`) on Linux only.
   - Measure instructions, cycles, and `.text` size before and after across `x86-64` and `aarch64`.

4. **Diagnose (and fix if in `mir2llvm`) the `h264_transform` `x86-64-v3` slowdown:**
   - Per [`docs/mir2llvm.md`](/docs/mir2llvm.md#what-it-builds) (lines 153, 164, 175), enabling `x86-64-v3` slows `h264_transform` by ~48% on `mir2llvm` (244–245 ns -> 361–362 ns, despite fewer instructions: 6,968 -> 5,624) **and** slows `mir2rs` as well (282–283 ns -> 388–389 ns through C; 250–260 ns -> 319–320 ns from Rust).
   - Disassemble the `x86-64` and `x86-64-v3` objects for [`rattle/h264_transform/src/vectors.rt`](/rattle/h264_transform/src/vectors.rt#L95-L153) (`forward` and `quant`) and profile with `perf stat`/`perf record` (e.g., store-forwarding stalls, AVX/SSE transitions, unaligned 256-bit vector loads/stores from [`mir2llvm/src/vector.rs`](/mir2llvm/src/vector.rs#L83-L122), or shuffle lowering) before assuming a split-store stall.
   - Compare `x86-64`, `x86-64-v3`, and `aarch64` (`just llvm-bench`), plus `wasm32` (`just llvm-web` and `.wasm` code size). If the root cause is in `mir2llvm`'s lowering, fix it with a targeted test and re-verify via `mir2llvm-tv`; if the root cause is shared LLVM/source codegen also affecting `mir2rs`, document the measured profile and file a focused follow-up issue instead of adding speculative workarounds.

5. **Verification (proven vs validated vs tested):**
   - **Proven:** Rattle's 64-bit MIR proofs are unchanged.
   - **Validated:** Run `just tv` (`mir2llvm-tv`) after every IR-affecting change, confirming all validated x86-64 and wasm32 functions remain green.
   - **Tested only:** Run pinned `just llvm-bench run` and `just llvm-bench compile` after each individual intervention on `x86-64` (baseline + `x86-64-v3`) and `aarch64` (`bench.py` targets native Linux/macOS hosts only), verify `wasm32` via `just llvm-web` and `.wasm` code-size comparison (keeping an intervention only when it shows no cross-target regression beyond measurement noise), run the library + hosted `fallible_allocations` unused-huge-allocation regression tests, update [`docs/mir2llvm.md`](/docs/mir2llvm.md) with the attributed measurements, and pass `just ci`.

## Related

- [mir2llvm: close 8%-39% runtime gap vs Rattle O3](https://github.com/kixel-ai/rattle2/issues/595) - parent tracking issue
- [Add ThinLTO across mir2llvm CGUs and opt-in allocator for standalone hosted binaries](/quest/m21/mir2llvm-thinlto-and-hosted-allocator.md) - follows this quest with multi-unit ThinLTO and standalone hosted allocators
- [Consume proved kixel-ai/rattle MIR optimization metadata in mir2llvm](/quest/m21/mir2llvm-consume-mir-opt-metadata.md) - follows once `kixel-ai/rattle` exports additive proved MIR metadata

## Hosts

- linux - runs `perf` attribution, `x86-64-v3` disassembly/profiling, `mir2llvm-tv`, and Rattle `-O3` comparison
- x86_64 - measures baseline `x86-64` and `x86-64-v3` against Rattle `-O3`
- aarch64 - verifies cross-target performance and regression thresholds on ARM64 Linux
