# Forked Rattle (`kixel-ai/rattle`) and native ARM64 proving

## Goal

Own a maintained fork of frozen `anthropics/rattle` (`3237c149`) in [`kixel-ai/rattle`](https://github.com/kixel-ai/rattle) so `azure-arm` (`aarch64-linux`, 128 cores / 512 GiB) runs native Rattle MIR proofs (`just check`, `just prove`, `just mir --upload`, `just ci`) as a full peer to `x86_64-linux`, and so we can land Wave 1 additive stdlib/compiler features (`sha256_rounds`/`sha256_schedule`, `carryless_mul`, bit ops, and fallible `VecDeque`/`HashMap`/`Vec::try_zeroed`) without being blocked on an unmaintained upstream.

Non-goals: a formally verified ARM64 processor/weak-memory model, a native ARM64 backend inside Rattle's `compiler/backend`, vendoring Rattle's 330–911 MB source tree into `rattle2`, or macOS native proving (deferred until Linux ARM64 is live).

## Plan

**Throwaway spike results (2026-12-26, `azure-arm` + `azure-x64`):**
- `antt` (2m 20s release) and `antt-facade` (2m 13s release) build on `aarch64-unknown-linux-gnu` with stable `rustc 1.100.1` and zero code edits; `antt-appendvec` (16/16), `antt-judge` (22/22), `antt/lib` (0.75s), `antt/lib/reals` (1.51s), and `antt/port/seplogic` (1.40s) all pass natively on `azure-arm`.
- Full `compiler/cli/rattle` (209 crates, dumped on `azure-x64` in 8s -> 44 MB `.mir` -> 160 MB JSON) has **56,176 functions** (2.01M MIR statements), **0 `dyn` traits (`with_witness`)**, **0 `asm fn`s**, **0 `async fn`s**, **0 `extern "C"`**, **1 `extern "Rust"` block** (`compiler/antt/src/facade.rt`, lowered by `rattle shims` to 141 portable `extern "C"` Rust shims; 136 reachable), **24 unique syscalls**, **7 vector ops** (all already supported in `mir2llvm`), **5 thread-locals**, and **4 missing intrinsics** (`spawn`, `map_pages`/`unmap_pages`/`remap_pages`, plus `#7d1` `inputs`).
- `rattle_ir::pkg::program` parsed the full 160 MB JSON in **1.21s**; `rattle_lower::mono::lower` monomorphized all **208,911 functions** of `rattle::run` in **2.32s** (2.0 GB peak RSS, 0 refused functions).
- AnTT keys `.oantt` caches by linker `--build-id`, so `aarch64-linux` gets its own `stdlib-<sha>.tar.zst` bundle built by running `stdlib.sh` on `azure-arm`.

**Architecture & order:**
1. In parallel in `rattle2`: add hosted OS runtime support to `mir2llvm` ([`/quest/m19/mir2llvm-hosted-runtime`](/quest/m19/mir2llvm-hosted-runtime.md)) and parallel LLVM codegen units + `extern "Rust"` shim wiring ([`/quest/m19/mir2llvm-parallel-cgus-and-rust-shims`](/quest/m19/mir2llvm-parallel-cgus-and-rust-shims.md)), while [`kixel-ai/rattle#1`](https://github.com/kixel-ai/rattle/issues/1) makes `bootstrap/image` portable to `aarch64-linux`.
2. Build full `compiler/cli/rattle` + `mirtext` + `interpret` + `lines` natively for `aarch64-linux` via `mir2llvm`, verify self-hosting ARM64 rebuilds, and prove byte-for-byte MIR parity against `x86_64-linux` ([`/quest/m19/arm64-rattle-build-and-parity`](/quest/m19/arm64-rattle-build-and-parity.md)).
3. Cut `snek`, Nix `rattle-root`, `sandbox.sh`, and `snek.toml` over to multi-arch proving so `azure-arm` is a full peer `just mir --upload` / `just ci` host ([`/quest/m19/snek-multi-arch-proving`](/quest/m19/snek-multi-arch-proving.md); follow-up host placement in [`kixel-ai/dotfiles#1750`](https://github.com/kixel-ai/dotfiles/issues/1750)).
4. Land Wave 1 additive fork features in one batched stdlib bump: lower newly exposed MIR ops in `mir2rs`/`mir2llvm` ([`/quest/m19/sha-ni-and-mir-ops-lowering`](/quest/m19/sha-ni-and-mir-ops-lowering.md), tracking [`kixel-ai/rattle#2`](https://github.com/kixel-ai/rattle/issues/2)), then bump `snek.toml` once and adopt fallible `VecDeque`/`HashMap`/`Vec::try_zeroed` ([`/quest/m19/adopt-wave1-fork-stdlib`](/quest/m19/adopt-wave1-fork-stdlib.md), tracking [`kixel-ai/rattle#3`](https://github.com/kixel-ai/rattle/issues/3)).

**What is proven vs tested:** Rattle's MIR proofs remain proven by AnTT identically on `x86_64-linux` and `aarch64-linux`. The `mir2llvm`-compiled `aarch64-linux` `rattle` executable is **tested** (matching upstream's own unverified x86-64 `build/rattle`, which links unverified Rust `antt` + musl without proofs), backed by differential byte-for-byte MIR parity against `x86_64-linux`.

**Decisions (2026-12-26, maintainer):**
- ✅ Separate fork repo [`kixel-ai/rattle`](https://github.com/kixel-ai/rattle), pinned in `snek.toml` with per-arch `stdlib` bundles on `mir.moq.dev` (rejected: vendoring ~330–911 MB / 25k–58k files into `rattle2`, which bloats git worktrees and Nix flake tree copies; rejected: git submodule).
- ✅ Compile full `compiler/cli/rattle` (+ `mirtext`, `interpret`, `lines`) to `aarch64-linux` via `mir2llvm` (parallel CGUs) + native Cargo-built `antt-facade` + 24-syscall C shim (rejected: writing a native ARM64 backend inside Rattle; rejected: stripping `compiler/backend` into a diverged prover-only CLI).
- ✅ Full peer `just mir --upload` proving authority on `azure-arm` once differential `.rti`/`.rtb`/`.mir` byte-parity against `x86_64-linux` passes across `rattle2` (rejected: dev/check-only ARM64 prover).
- ✅ Batch Wave 1 additive fork features (`sha256_rounds`/`sha256_schedule`, `carryless_mul`, bit ops in `core`; fallible `VecDeque`/`HashMap`/`Vec::try_zeroed` in `alloc`/`std`) after ARM64 proving lands, dropping [`m16/fallible-collections.md`](/quest/m16/README.md) (rejected: keeping external `fallible_collections` workaround; rejected: bundling `stdlib32` and `std::process` into Wave 1; rejected: deferring all additive features).
- ✅ Update [`AGENTS.md`](/AGENTS.md) and [`quest/README.md`](/quest/README.md) immediately to point missing-feature work at `kixel-ai/rattle` instead of upstream `anthropics/rattle` wishlist issues (rejected: deferring `AGENTS.md` edit until first pin cutover).
- ✅ Enable GitHub Issues on `kixel-ai/rattle` and track fork-side work as issues there ([`#1`](https://github.com/kixel-ai/rattle/issues/1), [`#2`](https://github.com/kixel-ai/rattle/issues/2), [`#3`](https://github.com/kixel-ai/rattle/issues/3)) (rejected: keeping issues disabled with plain `Waiting` notes).
