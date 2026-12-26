# [S] Adopt Wave 1 kixel-ai/rattle stdlib bump (sha256_* and fallible VecDeque/HashMap/Vec::try_zeroed)

## Goal

Cut [`snek.toml`](/snek.toml) over in one batched pin bump to the Wave 1 `kixel-ai/rattle` commit containing both [`kixel-ai/rattle#2`](https://github.com/kixel-ai/rattle/issues/2) (`sha256_*`, `carryless_mul`, bit ops) and [`kixel-ai/rattle#3`](https://github.com/kixel-ai/rattle/issues/3) (proven fallible `VecDeque`, `HashMap`, and `Vec::try_zeroed`), rebuild and upload both `x86_64-linux` and `aarch64-linux` `stdlib` bundles to `mir.moq.dev`, refresh `mir/sources.sha256` across `rattle2`, and adopt the new fallible stdlib APIs on `kuic_*` / `moq_track` / `slab_store` hot paths.

Non-goals: `stdlib32` (32-bit `core`/`alloc` proofs) or `std::process` (tracked separately after Wave 1).

## Plan

- **Single batched pin bump:**
  - Build and upload both `x86_64-linux` and `aarch64-linux` `stdlib-<sha>.tar.zst` bundles for the Wave 1 `kixel-ai/rattle` commit to `https://mir.moq.dev`.
  - Update `[rattle]` in [`snek.toml`](/snek.toml) and refresh `mir/sources.sha256` (and upload any changed `.rpkg.zst` bundles) via `just mir --upload` on `azure-arm`, verifying `snek prove --check` agrees byte-for-byte on `azure-x64`.
- **Adopt Wave 1 stdlib APIs:**
  - Replace copy-pasted `zeroed` / `Zeroed.antt` in [`rattle/slab_store`](/rattle/slab_store) with `Vec::try_zeroed`, and migrate `VecDeque`/`HashMap` hot paths in `kuic_*` and `moq_track` to the new fallible `alloc`/`std` methods under `specs/Allows.antt` `fallible_allocations` (eliminating the need for the dropped `m16/fallible-collections` workaround and unblocking [`/quest/m16/native-quic-relay`](/quest/m16/native-quic-relay.md)).
  - Update [`rattle/GUIDE.md`](/rattle/GUIDE.md) and [`.agents/skills/rattle/references/features.md`](/.agents/skills/rattle/references/features.md) to document the newly exposed `core` ops and fallible `VecDeque`/`HashMap`/`Vec::try_zeroed` APIs.
- **Verification (proven vs tested):**
  - **Proven:** 64-bit MIR of every migrated crate (`fallible_allocations` / zero `heap_aborts` via `specs/Allows.antt`).
  - **Tested only:** OOM-injection tests on migrated crates, `just parity`, and full `just ci` on both `azure-arm` and `azure-x64`.

## Required

- [/quest/m19/snek-multi-arch-proving](/quest/m19/snek-multi-arch-proving.md)
- [/quest/m19/sha-ni-and-mir-ops-lowering](/quest/m19/sha-ni-and-mir-ops-lowering.md)

## Waiting

- kixel-ai/rattle: [kixel-ai/rattle#2](https://github.com/kixel-ai/rattle/issues/2) and [kixel-ai/rattle#3](https://github.com/kixel-ai/rattle/issues/3) merged on `kixel-ai/rattle` `main` (verify via `gh issue list -R kixel-ai/rattle --state closed`)

## Related

- [Build an experimental native x86-64 Rattle QUIC relay](/quest/m16/native-quic-relay.md) - unblocks full `fallible_allocations` OOM-abort freedom on relay hot paths

## Hosts

- linux
- aarch64 - runs `just mir --upload` and `just ci` on `azure-arm`
- x86_64 - builds x86-64 `stdlib` bundle and verifies cross-arch parity
