# Vision

**Replace Rust and JavaScript/TypeScript with Rattle in every one of our repositories.** Write each core once in proven native Rattle, compile its MIR straight to every target we ship, and kill Rust↔JS divergence. This repo (becoming `snek`) is the LLM-first toolchain making Rattle painless enough to bet the stack on.

## Replace

- **Rust & JS/TS cores** (`moq`, `kodecs`, `klaw`, our services): protocols, codecs, parsers, routing, auth, and state machines live in native Rattle; only thin OS, async, driver, and DOM shells stay outside.
- **`rust2` & UniFFI:** `kixel-ai/rust2` is archived; jump straight to `snek ffi` and `snek js`, zero `rustc_private`.
- **`release-plz`:** fast, semver-phase-gated `snek release` (Rattle interfaces + Rust/FFI outputs) and `snek ffi publish`.
- **C/C++ codecs, Verus & mutants:** zero-`unsafe` proven `Simd` codecs (H.264/H.265/AAC/Opus/AEC/containers) matching AVX2/NEON/Wasm SIMD, retiring Verus, mutants, and redundant tests.
- **Rust in our toolchain:** `snek`, `mir2rs`, and Rust FFI glue are scaffolding; move the proof kernel, FFI runtime, and glue into proven native Rattle.

## Bold bets

- **Own `kixel-ai/rattle`, prove everywhere:** Upstream is frozen; never let Anthropic block us. Self-compile Rattle via `mir2llvm` so x86-64/ARM64 Linux and macOS prove natively—no `bwrap`, no Nix, pre-compiled releases.
- **One backend per target, fewest intermediates:**
  - *x86-64 Linux servers:* Rattle's native compiler—Rattle-native binaries (e.g. QUIC/MoQ relay) with Landlock, verified syscalls, OOM-abort freedom, and zero Rust on the hot path.
  - *FFI & non-x86-64 hosts:* `mir2llvm` straight to LLVM, skipping `rustc` (and C for Python/Kotlin/Node) with typed Rattle contracts instead of `void*`.
  - *Web:* `mir2wasmgc` (WasmGC + linear I/O) via `snek js`, one shared module per app over zero-copy WebTransport/WebCodecs/WebGPU.
  - *Rust & `crates.io`:* `mir2rs` emitting unchecked `unsafe` Rust on 64-bit, checked once at boundaries via newtypes.
- **Rethink code for Rattle:** Kill `Arc<Mutex<T>>` soup and brittle `async` Rust via single-owner sans-IO engines, linear obligations (sealing keys, wake tickets), lock-free rings, `mir2llvm-tv`, and native-Rattle `klaw` liveness.
- **LLM-first & CPU-first:** Expose Rattle types across bindings (zero hidden copies); optimize proving/CI for CPU time; benchmark native Rattle apart from LLVM/`rustc`.

## Anti-goals

- **No permanent shadow monorepo:** Graduate crates to owning repos; delete shadow ports and `parity/`.
- **No Rust dialect, `rt2rs`, or readable output:** Native `.rt` → MIR only.
- **No new syntax or verified non-x86-64 backends in Rattle:** Keep `kixel-ai/rattle` additive (stdlib, MIR ops, `mir2llvm` builds); constant-time asm stays in Lean (`rind`).
- **No unpulled backends or proof theater:** `mir2js`, `mir2wgsl`, `mir2ebpf`, `wasm2lean`, mutants, and Dart/C# stay dead without a consumer.
- **No hiding slow proofs behind committed MIR:** Fix compiler/cache speed for real CI.
