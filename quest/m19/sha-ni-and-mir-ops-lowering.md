# [M] Lower sha256_rounds/schedule, carryless_mul, and unexposed MIR ops in mir2rs and mir2llvm

## Goal

Decode and lower the MIR vector/bit ops that Rattle's compiler and `Syntax.antt` already define (`sha256_rounds`, `sha256_schedule`, `carryless_mul`, `widening_carryless_mul`, `bit_deposit`, `bit_extract`, `funnel_shl`, `funnel_shr`, `prefetch`) across [`rattle-ir`](/rattle-ir), [`mir2rs`](/mir2rs), [`mir2rs-rt`](/mir2rs-rt), [`mir2llvm`](/mir2llvm), and [`mir2llvm-tv`](/mir2llvm-tv), using hardware SHA-NI / ARMv8 SHA2 / PCLMUL / PMULL / BMI2 where available with tested scalar fallbacks.

Non-goals: bumping `snek.toml` or updating/proving [`rattle/sha256`](/rattle/sha256) and `snek_runner` (owned by [`/quest/m19/adopt-wave1-fork-stdlib`](/quest/m19/adopt-wave1-fork-stdlib.md) once [`kixel-ai/rattle#2`](https://github.com/kixel-ai/rattle/issues/2) lands), exposing `gather`/`scatter` or `masked_load`/`masked_store`, or constant-time side-channel proofs.

## Plan

Because `Syntax.antt`, `compiler/mir`, and Rattle's MIR interpreter already define the exact syntax and semantics of these ops in `3237c149`, translator lowering can land in parallel without waiting for `kixel-ai/rattle#2` or a `snek.toml` pin bump:

- **Decode & lower in `rattle-ir`, `mir2rs`, and `mir2llvm`:**
  - Remove refusals for `VectorOp::Sha256Rounds`, `VectorOp::Sha256Schedule`, `BinaryOp::CarrylessMul`, `WideOp::WideningCarrylessMul`, `BinaryOp::BitDeposit`, `BinaryOp::BitExtract`, and confirm `FunnelShl`/`FunnelShr`/`Prefetch` are wired end-to-end across `rattle-ir`, `mir2rs`, `mir2rs-rt`, and `mir2llvm`.
  - **Hardware dispatch + fallbacks:**
    - `Sha256Rounds` / `Sha256Schedule`: x86-64 SHA-NI (`_mm_sha256rnds2_epu32`, `_mm_sha256msg1_epu32`, `_mm_sha256msg2_epu32`, gated on `+sha` or runtime CPU feature dispatch matching existing AVX2 dispatch) and ARM64 Crypto SHA2 (`vsha256hq_u32`, `vsha256h2q_u32`, `vsha256su0q_u32`, `vsha256su1q_u32` on `+sha2`), with a clean scalar fallback on CPUs without SHA extensions, `wasm32`, and `armv7`.
    - `CarrylessMul` / `WideningCarrylessMul`: `pclmulqdq` (`+pclmulqdq`) / ARM64 `pmull` (`+aes`/`+pmull`) with portable fallback.
    - `BitDeposit` / `BitExtract`: BMI2 `pdep`/`pext` (`+bmi2`) with portable bit-loop fallback.
  - Extend [`mir2llvm-tv`](/mir2llvm-tv) SMT semantics for the new ops where representable in QF_BV so translation validation stays green.
- **Verification (proven vs tested):**
  - **Proven:** nothing new in this quest (no Rattle crate proofs change here; `rattle/sha256` migration is proved in [`/quest/m19/adopt-wave1-fork-stdlib`](/quest/m19/adopt-wave1-fork-stdlib.md)).
  - **Tested only:** hand-written MIR unit/integration fixtures exercising every new op across `mir2rs`, `mir2llvm`, hardware SHA-NI/SHA2/PCLMUL/BMI2 paths, and scalar fallbacks, verified bit-for-bit against FIPS 180-4 / GF(2) / BMI2 reference vectors and Rattle's MIR semantics on `x86_64`, `aarch64`, `wasm32`, and `armv7` (plus `mir2llvm-tv` on the lowered LLVM IR).

## Related

- [Adopt Wave 1 `kixel-ai/rattle` stdlib bump](/quest/m19/adopt-wave1-fork-stdlib.md) - bumps `snek.toml` once `kixel-ai/rattle#2` lands and migrates/proves `rattle/sha256` + `snek_runner` onto these ops
- [Let the native runner decide by default](/quest/m12/snek-native-rattle.md) - downstream consumer of the SHA-256 lowering

## Hosts

- linux
- x86_64 - tests SHA-NI, PCLMULQDQ, BMI2, and scalar fallback parity
- aarch64 - tests ARMv8 SHA2 and PMULL lowering natively
