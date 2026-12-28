# Vision

**Replace Rust and JavaScript/TypeScript with Rattle in every one of our repositories.** Write each core once in proven native Rattle, compile its MIR straight to every target we ship, and kill Rust↔JS divergence. This repo (becoming `snek`) is the LLM-first toolchain making Rattle painless enough to bet the stack on.

## Replace

- **Rust & JS/TS cores** (`moq`, `kodecs`, `klaw`, our services, eventually `rind`): protocols, codecs, parsers, routing, auth, and state machines live in native Rattle; only thin OS, async, driver, and DOM shells stay outside.
- **`rust2` & UniFFI:** `kixel-ai/rust2` is archived; jump straight to `snek ffi` and `snek js`, zero `rustc_private`.
- **`release-plz`:** fast, semver-phase-gated `snek release` (Rattle interfaces + Rust/FFI outputs) and `snek ffi publish`.
- **C/C++ codecs, Verus & mutants:** zero-`unsafe` proven `Simd` codecs (H.264/H.265/AAC/Opus/AEC/containers) matching AVX2/NEON/Wasm SIMD, retiring Verus, mutants, and redundant tests.
- **Rust in our toolchain:** `snek`, `mir2rs`, and Rust FFI glue are scaffolding; move the proof kernel, FFI runtime, and glue into proven native Rattle.

## Bold bets

- **Own `kixel-ai/rattle`, improve it freely, prove everywhere:** Upstream is frozen; never wait on Anthropic. Self-compile via `mir2llvm` so x86-64/ARM64 Linux and macOS prove natively (no `bwrap`/Nix, pre-compiled releases), and add major language, stdlib, proof, or AnTT optimizations whenever they pay off.
- **One backend per target (with a short-term x86-64 hybrid exception), fewest intermediates:**
  - *x86-64 Linux servers (hybrid LLVM-first short-term, `kixel-ai/rattle#27`):* Keep Rattle's verified x86-64 backend (`x86-model`) intact for self-hosting (the compiler binary itself remains trusted), verified x86-64 defaults (Rattle-native binaries such as QUIC/MoQ relays with Landlock, verified syscalls, OOM-abort freedom, zero Rust on the hot path), and long-term convergence. Short-term, route new MIR ops added in the fork (such as new codec/crypto SIMD ops and future relaxed atomics) through `mir2llvm`, and plan an explicit opt-in tested-only hosted `x86_64` Linux execution path (not yet implemented in `snek`, and requiring hosted-runtime expansion beyond its current basic syscalls) for unmodeled syscalls (`io_uring`, `SCM_RIGHTS`, `std::process::Command`). Proven claims stop at MIR; `mir2llvm-tv` translation-validates only the crates in `mir2llvm-tv/coverage.toml` before `opt`, while new ops, LLVM lowering, and hosted shims are tested only until validated.
  - *FFI & non-x86-64 hosts:* `mir2llvm` straight to LLVM, skipping `rustc` (and C for Python/Kotlin/Node) with typed Rattle contracts instead of `void*`.
  - *Web:* `snek js` — currently `mir2wasmgc` (frozen for new features), cutting over to `mir2llvm -> wasm32` (SMT-validated by `mir2llvm-tv` for the ten crates in `coverage.toml` before `opt`; runtime and JS binding tested only) with one shared module per app over zero-copy WebTransport/WebCodecs/WebGPU.
  - *Rust & `crates.io`:* `mir2rs` emitting unchecked `unsafe` Rust on 64-bit, checked once at boundaries via newtypes.
- **Rethink code for Rattle:** Kill `Arc<Mutex<T>>` soup and brittle `async` Rust via single-owner sans-IO engines, linear obligations (sealing keys, wake tickets), lock-free rings, `mir2llvm-tv`, and native-Rattle `klaw` liveness.
- **LLM-first & CPU-first:** Expose Rattle types across bindings (zero hidden copies); optimize proving/CI for CPU time; benchmark native Rattle apart from LLVM/`rustc`.

## Anti-goals

- **No permanent shadow monorepo:** Graduate crates to owning repos; delete shadow ports and `parity/`.
- **No Rust dialect, `rt2rs`, or readable output:** Native `.rt` → MIR only.
- **No verified non-x86-64 ISA backend in Rattle:** Use `mir2llvm` off x86-64 instead of verifying another CPU model.
- **No premature `rind` rewrite:** Keep `rind` on Lean while adoption is the bottleneck; move to Rattle later.
- **No dropped/unpulled targets:** `mir2js`, `wasm2lean`, mutants, Dart, C#, and React Native are dropped; `mir2wgsl`/`mir2ebpf` stay parked until a shipping consumer pulls them.
- **No hiding slow proofs behind committed MIR:** Fix compiler/cache speed for real CI.
