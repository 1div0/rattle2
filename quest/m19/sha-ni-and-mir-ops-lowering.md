# [M] Lower sha256_rounds/schedule, carryless_mul, and newly exposed MIR ops in mir2rs and mir2llvm

## Goal

Support the newly exposed `library/core` MIR ops from [`kixel-ai/rattle#2`](https://github.com/kixel-ai/rattle/issues/2) (`sha256_rounds`, `sha256_schedule`, `carryless_mul`, `widening_carryless_mul`, `bit_deposit`, `bit_extract`, `funnel_shl`, `funnel_shr`, `prefetch`) in [`rattle-ir`](/rattle-ir), [`mir2rs`](/mir2rs), [`mir2llvm`](/mir2llvm), and [`mir2llvm-tv`](/mir2llvm-tv), using hardware SHA-NI / ARMv8 SHA2 / PCLMUL / PMULL where available with tested fallbacks, and accelerate [`rattle/sha256`](/rattle/sha256) and `snek_runner`.

Non-goals: exposing `gather`/`scatter` or `masked_load`/`masked_store` unless needed by a concrete crate, or constant-time side-channel proofs.

## Plan

- **Decode & lower in `rattle-ir`, `mir2rs`, and `mir2llvm`:**
  - Remove refusals for `VectorOp::Sha256Rounds`, `VectorOp::Sha256Schedule`, `BinaryOp::CarrylessMul`, `WideOp::WideningCarrylessMul`, `BinaryOp::BitDeposit`, `BinaryOp::BitExtract`, and confirm `FunnelShl`/`FunnelShr`/`Prefetch` are wired end-to-end across `rattle-ir`, `mir2rs`, `mir2rs-rt`, and `mir2llvm`.
  - **Hardware dispatch + fallbacks:**
    - `Sha256Rounds` / `Sha256Schedule`: x86-64 SHA-NI (`_mm_sha256rnds2_epu32`, `_mm_sha256msg1_epu32`, `_mm_sha256msg2_epu32`, gated on `+sha` or runtime CPU feature dispatch matching existing AVX2 dispatch) and ARM64 Crypto SHA2 (`vsha256hq_u32`, `vsha256h2q_u32`, `vsha256su0q_u32`, `vsha256su1q_u32` on `+sha2`), with a clean scalar fallback on CPUs without SHA extensions, `wasm32`, and `armv7`.
    - `CarrylessMul` / `WideningCarrylessMul`: `pclmulqdq` (`+pclmulqdq`) / ARM64 `pmull` (`+aes`/`+pmull`) with portable fallback.
    - `BitDeposit` / `BitExtract`: BMI2 `pdep`/`pext` (`+bmi2`) with portable bit-loop fallback.
  - Extend [`mir2llvm-tv`](/mir2llvm-tv) SMT semantics for the new ops where representable in QF_BV so translation validation stays green.
- **Accelerate `rattle/sha256` & `snek_runner`:**
  - Once `core` exposes `sha256_rounds`/`sha256_schedule`, update [`rattle/sha256`](/rattle/sha256) (used by `snek_runner` / `snek_key`) to prove equivalence against the FIPS 180-4 spec using the hardware-backed ops, measuring compiler-hashing latency on both `x86_64` and `aarch64` to unblock [`/quest/m12/snek-native-rattle`](/quest/m12/snek-native-rattle.md).
- **Verification (proven vs tested):**
  - **Proven:** 64-bit MIR of `rattle/sha256` matches the SHA-256 specification (no timing/constant-time claim).
  - **Tested only:** differential tests comparing `mir2rs`, `mir2llvm`, hardware SHA-NI/SHA2/PCLMUL/BMI2 paths, and scalar fallbacks bit-for-bit against Rattle's MIR interpreter on `x86_64`, `aarch64`, `wasm32`, and `armv7` (plus `mir2llvm-tv` on the lowered LLVM IR).

## Waiting

- kixel-ai/rattle: [kixel-ai/rattle#2](https://github.com/kixel-ai/rattle/issues/2) (exposing `sha256_rounds`/`sha256_schedule`, `carryless_mul`, `bit_deposit`/`bit_extract`, `funnel_{shl,shr}`, `prefetch` in `library/core`) merged on `kixel-ai/rattle` `main` (verify via `gh issue view 2 -R kixel-ai/rattle`)

## Related

- [Let the native runner decide by default](/quest/m12/snek-native-rattle.md) - removes the 0.2s SHA-256 hashing blocker on `snek_runner`
- [Adopt Wave 1 `kixel-ai/rattle` stdlib bump](/quest/m19/adopt-wave1-fork-stdlib.md) - bundles the pin bump with fallible stdlib APIs

## Hosts

- linux
- x86_64 - tests SHA-NI, PCLMULQDQ, BMI2, and interpreter parity
- aarch64 - tests ARMv8 SHA2 and PMULL lowering natively
