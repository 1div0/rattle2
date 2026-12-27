# [S] Adopt kixel-ai/rattle sha256_* stdlib bump for rattle/sha256

## Goal

Cut [`snek.toml`](/snek.toml) over to the `kixel-ai/rattle` commit exposing `sha256_rounds` / `sha256_schedule` in `core` ([`kixel-ai/rattle#2`](https://github.com/kixel-ai/rattle/issues/2)), rebuild and upload both `x86_64-linux` and `aarch64-linux` `stdlib` bundles to `mir.moq.dev`, refresh `mir/sources.sha256` across `rattle2`, and accelerate and prove [`rattle/sha256`](/rattle/sha256) (used by `snek_runner` / `snek_key`) using the new `core` SHA-256 ops.

Non-goals: lowering or adopting uncalled ops (`carryless_mul`, bit ops), prematurely retiring [`rattle/fallible_collections`](/rattle/fallible_collections) (just landed in `#457`; adopting fallible `alloc`/`std` `VecDeque`/`HashMap`/`Vec::try_zeroed` from [`kixel-ai/rattle#3`](https://github.com/kixel-ai/rattle/issues/3) stays decoupled until `#3` lands and `native-quic-relay` actually needs it), `stdlib32`, or `std::process`.

## Plan

Decided 2026-12-26: ✅ decouple the `sha256_*` pin bump (`kixel-ai/rattle#2`) from `kixel-ai/rattle#3` (fallible `VecDeque`/`HashMap`/`Vec::try_zeroed`) and stop coupling it with retiring `rattle/fallible_collections` (which just landed in `#457`), keeping this quest tight and immediately actionable once `#2` lands (rejected: blocking SHA-NI acceleration on rewriting `alloc`/`std` collections and churning `#457`).

- **Multi-arch pin bump:**
  - Build and upload `stdlib-<sha>.tar.zst` bundles for **every platform currently pinned in [`snek.toml`](/snek.toml)** (`x86_64-linux`, `aarch64-linux`, and `aarch64-darwin` if [`/quest/m19/macos-arm64-proving.md`](/quest/m19/macos-arm64-proving.md) has already landed) at the `kixel-ai/rattle#2` commit to `https://mir.moq.dev` so no pinned platform is left with stale hashes against the bumped `rattle.commit`.
  - Update `[rattle]` in [`snek.toml`](/snek.toml) and refresh `mir/sources.sha256` (and upload any changed `.rpkg.zst` bundles) via `just mir --upload` on `azure-arm`, verifying `snek prove --check` agrees byte-for-byte on `azure-x64` (and `mini` if `aarch64-darwin` is pinned).
- **Accelerate `rattle/sha256` & `snek_runner`:**
  - Update [`rattle/sha256`](/rattle/sha256) (used by `snek_runner` / `snek_key`) to use `core`'s newly exposed `sha256_rounds` / `sha256_schedule`, prove equivalence against the FIPS 180-4 specification, and measure compiler-hashing latency on both `x86_64` and `aarch64`.
  - Update [`rattle/GUIDE.md`](/rattle/GUIDE.md) and [`.agents/skills/rattle/references/features.md`](/.agents/skills/rattle/references/features.md) to document `sha256_rounds` / `sha256_schedule`.
- **Verification (proven vs tested):**
  - **Proven:** 64-bit MIR of `rattle/sha256` (FIPS 180-4 equivalence; no timing/constant-time claim).
  - **Tested only:** differential parity of `rattle/sha256` and `mir2rs`/`mir2llvm` hardware SHA-NI/SHA2 paths against Rattle's MIR interpreter, `just parity`, and full `just ci` on both `azure-arm` and `azure-x64`.

## Required

- [/quest/m19/snek-multi-arch-proving](/quest/m19/snek-multi-arch-proving.md)

## Waiting

- kixel-ai/rattle: [kixel-ai/rattle#2](https://github.com/kixel-ai/rattle/issues/2) (`sha256_rounds`/`sha256_schedule` exposed in `core`) merged on `kixel-ai/rattle` `main` (verify via `gh issue view 2 -R kixel-ai/rattle`)

## Related

- [Let the native runner decide by default](https://github.com/kixel-ai/rattle2/pull/470) - checks the compiler with parallel SHA-256 readers in `snek_runner`

## Hosts

- linux
- aarch64 - runs `just mir --upload` and `just ci` on `azure-arm`
- x86_64 - builds x86-64 `stdlib` bundle and verifies cross-arch parity
