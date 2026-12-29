# [M] Lower crypto SIMD (AES, SHA-512) and zeroize_bytes in mir2llvm and mir2rs

## Goal

Thread `simd::aes::{enc_round, enc_last, dec_round, dec_last, imc, keygen_assist}`, `simd::sha512::{rounds, schedule}`, and `BulkOp::zeroize_bytes` (`core::mem::zeroize_bytes`) from `kixel-ai/rattle` through [`rattle/mirtext`](/rattle/mirtext), [`rattle-ir`](/rattle-ir), [`rattle-lower`](/rattle-lower), [`mir2llvm`](/mir2llvm), [`mir2rs`](/mir2rs), and [`mir2llvm-tv`](/mir2llvm-tv):

- `mir2llvm` lowers `simd::aes::*` to x86 AES-NI/VAES and ARMv8 AES intrinsics, `simd::sha512::*` to x86 SHA-512 and ARMv8 SHA-512 (`+sha3`) intrinsics, with feature-gated scalar fallbacks on targets lacking hardware crypto (including `wasm32`).
- `mir2llvm` lowers `BulkOp::zeroize_bytes` to an un-elidable wipe using volatile `@llvm.memset` + a target-appropriate compiler barrier (with a zero-length/null-pointer guard and without native `asm sideeffect` on `wasm32`) so `-O3` LLVM dead-store elimination cannot strip wipes of dead stack or heap secrets.
- `mir2rs` lowers `simd::aes::*` (using a table-free algebraic S-box, with no secret-indexed lookup tables) and `simd::sha512::*` to **scalar-correct** helpers in [`mir2rs-rt`](/mir2rs-rt) and lowers `BulkOp::zeroize_bytes` to a zero-length-guarded volatile byte wipe + compiler fence.
- Verified with NIST FIPS-197 (AES-128/256) and FIPS-180-4 (SHA-512) known-answer tests, differential interpreter parity, scalar fallback tests, `-O3` dead-store retention tests across x86-64, AArch64, and `wasm32`, and `mir2llvm-tv` where SMT modeling permits.

Non-goals: calling non-portable C23 `memset_explicit` from freestanding `runtime.c`/`wasm32.c`, duplicating full hardware AES/SHA-512 intrinsics inside `mir2rs`, making formal constant-time or side-channel proofs for scalar fallbacks, or formally proving dead-store retention under `-O3` in `mir2llvm-tv` (retention is explicitly tested on optimized artifacts).

## Plan

Decided 2026-12-28 (maintainer, `/quest-import` for [`kixel-ai/rattle2#596`](https://github.com/kixel-ai/rattle2/issues/596)):
- ✅ Split `#596` into three independently gated `Waiting` quests in `quest/m21/`, matching `kixel-ai/rattle`'s companion `m1`/`m2` quests and distinct correctness/security bars (rejected: single combined `[XL]` quest; deferring quest creation until `kixel-ai/rattle` PRs land).
- ✅ Keep `mir2rs` **scalar-correct** for the new codec/crypto SIMD ops while giving `mir2llvm` full x86-64/AArch64/`wasm32` hardware SIMD/crypto intrinsics with scalar fallbacks (rejected: duplicating full hardware SIMD/crypto intrinsics in both `mir2llvm` and `mir2rs`).
- ✅ Lower `BulkOp::zeroize_bytes` in `mir2llvm` using volatile `@llvm.memset` + target-appropriate compiler barrier (with zero-length/null-pointer guard, avoiding `asm sideeffect` on `wasm32`) rather than non-portable libc `memset_explicit` (rejected: calling `memset_explicit` from freestanding `runtime.c`/`wasm32.c`, which conflicts with the minimal freestanding symbol allowlist in [`mir2llvm/src/system.rs`](/mir2llvm/src/system.rs#L20-L94) and `Target::Wasm32 => &[]`).

Exact wire tags and operand shapes are provisional until `kixel-ai/rattle`'s `quest/m1/crypto-simd-and-zeroize-mir-ops.md` ([`kixel-ai/rattle#39`](https://github.com/kixel-ai/rattle/pull/39)) lands on `kixel-ai/rattle` `main`. If `[rattle].commit` in [`snek.toml`](/snek.toml) does not yet contain `#39`'s merge commit when this quest starts: if [`kixel-ai/rattle#56`](https://github.com/kixel-ai/rattle/pull/56) is already an ancestor of `#39`'s merge commit and [`/quest/m21/lower-relaxed-atomics-and-fences.md`](/quest/m21/lower-relaxed-atomics-and-fences.md) has not yet landed, land `lower-relaxed-atomics-and-fences.md` first (so `rattle-ir` accepts `.relaxed` when bumping the pin); otherwise bump `[rattle]` in [`snek.toml`](/snek.toml) to `#39`'s merge commit (or another commit containing `#39` without `#56`) and rebuild/upload per-arch `stdlib` bundles in this PR. In particular, verify `BulkOp::zeroize_bytes`'s operand arity on merge (`kixel-ai/rattle#39` provisionally emits three operands `(dst, 0u8, len)` matching `Bulk::Fill`, where the byte operand is required to be `0`).

- **MIR export, IR decoding, and shared middle-end (`rattle/mirtext`, `rattle-ir`, `rattle-lower`):**
  - Update `vector()` in [`rattle/mirtext/src/print.rt`](/rattle/mirtext/src/print.rt#L475-L510) to print all six AES variants and two SHA-512 variants explicitly (mirroring `Sha256Rounds`/`Sha256Schedule`). `Statement::Bulk` at [`rattle/mirtext/src/print.rt`](/rattle/mirtext/src/print.rt#L444-L446) already formats `BulkOp` via `snake(op)`—verify it emits `"zeroize_bytes"` against the pinned compiler, refresh MIR hashes across the repo via `just mir --upload` (no crate name, since `mirtext` is not a crate), and rebuild the ARM64 helper bundle under `nix develop .#llvm` with updated `helpers.sha256` per [`docs/proving.md`](/docs/proving.md#the-arm64-bundle).
  - Add `Bulk::Zeroize` in [`rattle-ir/src/words.rs`](/rattle-ir/src/words.rs#L124-L131) and [`rattle-ir/src/syntax.rs`](/rattle-ir/src/syntax.rs#L309-L314), and add the eight crypto `Vector` variants in [`rattle-ir/src/pkg/wire.rs`](/rattle-ir/src/pkg/wire.rs#L169-L185), [`rattle-ir/src/pkg/decode.rs`](/rattle-ir/src/pkg/decode.rs#L277-L334), [`rattle-ir/src/syntax.rs`](/rattle-ir/src/syntax.rs#L318-L338) + [`L528-L540`](/rattle-ir/src/syntax.rs#L528-L540), [`rattle-ir/src/pkg/text.rs`](/rattle-ir/src/pkg/text.rs#L347-L372), and [`rattle-ir/src/parse.rs`](/rattle-ir/src/parse.rs#L707-L718).
  - Verify `rattle-lower` ([`rattle-lower/src/mono/effects.rs`](/rattle-lower/src/mono/effects.rs#L295-L300), [`L337-L345`](/rattle-lower/src/mono/effects.rs#L337-L345), and [`rattle-lower/src/mono/share.rs`](/rattle-lower/src/mono/share.rs#L336-L358)) preserves `EffectFlags::USES_SIMD` and deduplication keys for AES/SHA-512 and `Bulk::Zeroize`.
- **Crypto SIMD hardware + scalar-fallback lowering in `mir2llvm`:**
  - Update `operands()` in [`mir2llvm/src/once.rs`](/mir2llvm/src/once.rs#L104-L122) to report every operand of the AES and SHA-512 `Vector` variants.
  - Extend [`mir2llvm/src/target.rs`](/mir2llvm/src/target.rs#L58-L86) (following `has_sha256()` and `enabled()` feature-disable propagation for `-crypto`/`-neon`/`-sse2`/`-avx`) with `has_aes()` and `has_sha512()` (always `false` on `wasm32`; verify exact LLVM feature names against `llc -mattr=help`, noting AArch64 SHA-512 uses `+sha3` in LLVM).
  - Add `mir2llvm/src/vector/aes.rs` and `mir2llvm/src/vector/sha512.rs` modeled directly on [`mir2llvm/src/vector/sha256.rs`](/mir2llvm/src/vector/sha256.rs#L1-L145) and wired from [`mir2llvm/src/vector.rs`](/mir2llvm/src/vector.rs#L250-L296):
    - **AES:** map `enc_round`, `enc_last`, `dec_round`, `dec_last`, `imc`, and `keygen_assist` to x86 AES-NI (`@llvm.x86.aesni.*`, or VAES where widened) and ARMv8 Crypto (`@llvm.aarch64.crypto.aese`/`aesmc`/`aesd`/`aesimc`, carefully matching ARM's `AddRoundKey`-before-`SubBytes` semantics vs x86's `AddRoundKey`-after-`MixColumns` semantics and handling `keygen_assist` without a single ARM instruction via S-box `aese` + rotate/XOR). Provide an algebraic/register-operation scalar fallback (matching `kixel-ai/rattle#39` without secret-indexed lookup tables where feasible) when hardware AES is unavailable, logging `goes_by_lane`.
    - **SHA-512:** map `rounds` and `schedule` to x86 SHA-512 (`@llvm.x86.vsha512rnds2`/`vsha512msg1`/`vsha512msg2`) and ARMv8 SHA-512 (`@llvm.aarch64.crypto.sha512h`/`sha512h2`/`sha512su0`/`sha512su1`), with exact FIPS-180-4 scalar fallback when hardware SHA-512 is unavailable.
    - Refuse wrong lane counts/types loudly.
- **Un-elidable `BulkOp::zeroize_bytes` lowering in `mir2llvm`:**
  - Extend `Body::bulk()` in [`mir2llvm/src/body.rs`](/mir2llvm/src/body.rs#L711-L753) (where `Bulk::Fill` at [`L732-L735`](/mir2llvm/src/body.rs#L732-L735) explicitly notes non-volatile `@llvm.memset` does not wipe a secret):
    - Validate operand types/arity (and if 3-operand `(dst, byte, len)`, enforce that the fill byte is zero or refuse).
    - Branch around `len == 0` so a zero-length slice with a null or dangling pointer never executes a volatile memory access.
    - Inside the non-zero branch, emit `call void @llvm.memset.p0.{word}(ptr %dst, i8 0, {word} %len, i1 true)` (volatile `i1 true`) followed by a compiler barrier: on native x86-64/AArch64 emit `call void asm sideeffect "", "r,~{memory}"(ptr %dst)` (matching `Intrinsic::BlackBox` at [`mir2llvm/src/intrinsic.rs`](/mir2llvm/src/intrinsic.rs#L54-L56)); on `wasm32`, avoid `asm sideeffect` per the settled decision above (relying on volatile `@llvm.memset`—and verifying via the `-O3` `.wasm` disassembly retention test that LLVM retains the zeroing store without an extra inline-asm barrier, or adding a non-inline-asm `wasm32` barrier if `-O3` ever drops it).
- **Scalar-correct lowering in `mir2rs` & `mir2rs-rt`:**
  - Add scalar-correct `rt::aes_*`, `rt::sha512_*`, and `rt::zeroize_bytes` in [`mir2rs-rt/src/rt.rs`](/mir2rs-rt/src/rt.rs#L370-L500) / [`L889-L896`](/mir2rs-rt/src/rt.rs#L889-L896), wired in [`mir2rs/src/body.rs`](/mir2rs/src/body.rs#L685-L706) and [`L876-L904`](/mir2rs/src/body.rs#L876-L904) with explicit refusal on mismatched lane types or non-zero fill operands:
    - Because `rt::aes_*` is the **only** AES path in `mir2rs` (even on hosts with AES-NI), implement `rt::aes_*` using the same **table-free algebraic S-box** (no secret-indexed 256-byte lookup tables) to avoid cache-timing leaks across all hosts, while stating explicitly in docs that no formal constant-time guarantee is claimed.
    - Implement `rt::zeroize_bytes` with a `size == 0` guard, volatile zero writes across `0..size`, and `core::sync::atomic::compiler_fence(Ordering::SeqCst)` / `core::hint::black_box`.
- **Translation validation in `mir2llvm-tv`:**
  - Update `known_call` in [`mir2llvm-tv/src/target.rs`](/mir2llvm-tv/src/target.rs#L877-L885) (which currently returns `"a volatile copy"` for any `llvm.memset` whose volatile flag is not `false`) so volatile `i1 true` is permitted **only** for `Bulk::Zeroize` (continuing to reject volatile `Bulk::Fill`), and extend [`mir2llvm-tv/src/lockstep.rs`](/mir2llvm-tv/src/lockstep.rs#L1255-L1340) + [`mir2llvm-tv/src/target.rs`](/mir2llvm-tv/src/target.rs#L230-L260) to check the zero-length guard, require `i1 true` on `@llvm.memset`, validate functional zeroing equivalence, and add a negative control confirming `mir2llvm-tv` rejects a `Bulk::Zeroize` lowering that regresses to `i1 false`.
  - Extend [`mir2llvm-tv/src/source.rs`](/mir2llvm-tv/src/source.rs#L1245-L1260) and [`mir2llvm-tv/src/target.rs`](/mir2llvm-tv/src/target.rs#L1028-L1075) for SHA-512 (and AES rounds/intrinsic lane wiring where SMT bitvector solving is tractable; record any explicit `coverage.toml` solver boundary transparently).
- **Documentation updates:**
  - Update [`rattle/GUIDE.md`](/rattle/GUIDE.md#secrets-stay-foreign) (lines 217–223) to document `core::mem::zeroize_bytes` (`Bulk::Zeroize`) alongside `[T]::fill`, keeping explicit that functional zeroing is proved, dead-store retention is tested rather than proved, and no formal constant-time guarantee is claimed for AES/SHA-512.
- **Verification (proven vs tested):**
  - **Proven:** 64-bit Rattle MIR functional correctness of `core::simd::aes`, `core::simd::sha512`, and `core::mem::zeroize_bytes` (functional zeroing on return, not dead-store retention; proved in `kixel-ai/rattle`).
  - **Tested only:** [`rattle/mirtext`](/rattle/mirtext) (unproved per [`docs/proving.md`](/docs/proving.md#the-package-of-a-crate)), everything from `rattle-ir` on, and dead-store retention:
    1. **NIST KATs & differential interpreter parity:** FIPS-197 AES-128/256 and FIPS-180-4 SHA-512 vectors through Rattle's interpreter, `mir2llvm` (both hardware-crypto enabled and `-aes`/`-sha512`/`-sha3` scalar fallbacks), and `mir2rs` on x86-64, AArch64, and `wasm32`.
    2. **`-O3` dead-store retention tests:** compile a function that initializes a stack secret, calls `zeroize_bytes`, and returns without reading the buffer again at `-O3` on x86-64, AArch64, and `wasm32`, and assert the emitted machine code / `.wasm` still contains the zeroing store (plus a negative control confirming `fill_bytes` *is* eliminated or that removing the volatile/barrier causes the test to fail). Also test zero-length and null-pointer `zeroize_bytes` calls.
    3. `mir2llvm-tv` validation + full `just ci`.

## Waiting

- kixel-ai/rattle: `quest/m1/crypto-simd-and-zeroize-mir-ops.md` ([`kixel-ai/rattle#39`](https://github.com/kixel-ai/rattle/pull/39)) lands on `kixel-ai/rattle` `main`. Check `gh pr view 39 --repo kixel-ai/rattle --json state,mergeCommit` (if `[rattle].commit` in [`snek.toml`](/snek.toml) does not yet contain that merge commit, bumping `snek.toml` and rebuilding per-arch `stdlib` bundles is part of this quest's Plan).

## Related

- [mir2llvm & mir2rs: lower new Rattle MIR ops (codec SIMD, AES/SHA-512, zeroize_bytes, Relaxed/RMW atomics)](https://github.com/kixel-ai/rattle2/issues/596) - parent issue (closed by the final sibling quest)
- [Lower codec SIMD MIR ops and masked vector loads/stores in mir2llvm and mir2rs](/quest/m21/lower-codec-simd-and-masked-ops.md) - sibling `m21` MIR-lowering quest
- [Lower Order::Relaxed and ordered fences in mir2llvm, mir2rs, and mir2llvm-tv](/quest/m21/lower-relaxed-atomics-and-fences.md) - sibling `m21` MIR-lowering quest that closes `#596`

## Hosts

- linux
- x86_64 - runs AES-NI/SHA-512 hardware & scalar-fallback KATs, `-O3` dead-store retention checks (x86-64 + `wasm32`), and `mir2llvm-tv`
- aarch64 - runs ARMv8 AES/SHA-512 hardware & scalar-fallback KATs and AArch64 `-O3` dead-store retention checks
