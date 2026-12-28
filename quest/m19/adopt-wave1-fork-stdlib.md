# [S] Adopt kixel-ai/rattle sha256_* stdlib bump for rattle/sha256

> **Status (2026-12-28):** The fork pin and Linux bundles are adopted. The scalar SHA-256 implementation remains shipped because the generic Rattle and hosted backends measured slower with the new operations. Keep this quest record until a shipped backend emits SHA-NI or SHA2 and the end-to-end runner is faster.

## Goal

Cut [`snek.toml`](/snek.toml) over to the `kixel-ai/rattle` commit exposing `sha256_rounds` / `sha256_schedule` in `core` ([`kixel-ai/rattle#2`](https://github.com/kixel-ai/rattle/issues/2)), rebuild and upload both `x86_64-linux` and `aarch64-linux` `stdlib` bundles to `mir.moq.dev`, refresh `mir/sources.sha256` across `rattle2`, and measure whether [`rattle/sha256`](/rattle/sha256) (used by `snek_runner` / `snek_key`) can use the new `core` SHA-256 ops without slowing shipped backends.

Non-goals: lowering or adopting uncalled ops (`carryless_mul`, bit ops), a 32-bit standard library, or `std::process`.

## Plan

Decided 2026-12-26: ✅ decouple the `sha256_*` pin bump (`kixel-ai/rattle#2`) from `kixel-ai/rattle#3` (fallible `VecDeque`/`HashMap`/`Vec::try_zeroed`) and stop coupling it with retiring `rattle/fallible_collections` (which landed in `#457` and is deleted since), keeping this quest tight and immediately actionable once `#2` lands (rejected: blocking SHA-NI acceleration on rewriting `alloc`/`std` collections and churning `#457`).

- **Multi-arch pin bump:**
  - Build and upload `stdlib-<sha>.tar.zst` bundles for **every platform currently pinned in [`snek.toml`](/snek.toml)** (`x86_64-linux`, `aarch64-linux`, and `aarch64-darwin` if [`/quest/m19/macos-arm64-proving.md`](/quest/m19/macos-arm64-proving.md) has already landed) at the `kixel-ai/rattle#2` commit to `https://mir.moq.dev` so no pinned platform is left with stale hashes against the bumped `rattle.commit`.
  - Update `[rattle]` in [`snek.toml`](/snek.toml) and refresh `mir/sources.sha256` (and upload any changed `.rpkg.zst` bundles) via `just mir --upload` on `azure-arm`, verifying `snek prove --check` agrees byte-for-byte on `azure-x64` (and `mini` if `aarch64-darwin` is pinned).
- **Accelerate `rattle/sha256` & `snek_runner`:**
  - Keep [`rattle/sha256`](/rattle/sha256) on its scalar implementation until a shipped backend selects the newly exposed `core` operations. The attempted SIMD port proved equivalent but measured slower on both `x86_64` and `aarch64`.
  - Update [`rattle/GUIDE.md`](/rattle/GUIDE.md) and [`.agents/skills/rattle/references/features.md`](/.agents/skills/rattle/references/features.md) to document `sha256_rounds` / `sha256_schedule`.
- **Verification (proven vs tested):**
  - **Proven:** 64-bit MIR of the shipped scalar `rattle/sha256` (FIPS 180-4 equivalence; no timing/constant-time claim). The fork operations and translated hardware paths remain tested.
  - **Tested only:** differential parity of `rattle/sha256` and `mir2rs`/`mir2llvm` hardware SHA-NI/SHA2 paths against Rattle's MIR interpreter, `just parity`, and full `just ci` on both `azure-arm` and `azure-x64`.

## Related

- [Let the native runner decide by default](https://github.com/kixel-ai/rattle2/pull/470) - checks the compiler with parallel SHA-256 readers in `snek_runner`

## Hosts

- linux
- aarch64 - runs `just mir --upload` and `just ci` on `azure-arm`
- x86_64 - builds x86-64 `stdlib` bundle and verifies cross-arch parity
