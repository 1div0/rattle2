# [S] Lock permanent snek runtime and kernel guarantees with Allows.antt and Guarantee.antt

## Goal

Add `specs/Allows.antt` effect policies and `proofs/Guarantee.antt` (`main-guarantee` equality checked by `refl`) to `snek`'s permanent runtime, proof-kernel, and confinement crates so zero-allocation hot paths, zero-syscall pure kernels, and top-level binary confinement guarantees are proven at the MIR level and cannot silently regress.

Non-goals: touching frozen shadow ports (`moq_*`, `kuic_*`, `hls*`, `webrtc_*`, `kodecs_*`), modifying `rattle/snek_runner`'s C axioms (`process.c`), or refactoring `rattle/ffi_runtime` internals beyond minimal cleanup if an unexpected allocation is uncovered.

## Plan

Decided 2026-12-28 (maintainer, `/quest-plan`):
- ✅ Lock `snek`'s own permanent TCB/runtime crates (`mir2llvm_wide`, `sha256`, `ffi_runtime` hot paths, `snek_key`..`snek_standing`, `lockdown/probe`, `native_relay`) with `specs/Allows.antt` and `proofs/Guarantee.antt`, keeping frozen shadow ports untouched (rejected: adding `Allows.antt` to shadow ports scheduled for evacuation; relying on informal review to preserve `#![never_panics]` and confinement claims).

1. **Add `specs/Allows.antt` to permanent runtime & kernel crates:**
   - [`rattle/mir2llvm_wide`](/rattle/mir2llvm_wide): `""` = `no_more`, proving every wide-arithmetic helper compiled into `mir2llvm` allocates zero heap memory and makes zero syscalls.
   - [`rattle/sha256`](/rattle/sha256): `""` = `no_more`, allowing `allocations` only on `sha256` (which pads an owned `Vec<u8>`), proving `initial`/`compress`/`bytes` and streaming helpers never allocate.
   - [`rattle/ffi_runtime`](/rattle/ffi_runtime): audit with `""` = `no_more` in `just check ffi_runtime` to confirm which functions allocate (e.g., `handle::Handle::new` at [`rattle/ffi_runtime/src/handle.rt:81`](/rattle/ffi_runtime/src/handle.rt#L81)), then set `""` = `no_more` with explicit narrow `allocations` (or `fallible_allocations`) entries only for constructor/parking paths so all hot FFI borrow/lend/lane/gate/cross calls are **proven** zero-allocation.
   - Six proof-kernel crates (`rattle/snek_key`, `rattle/snek_ledger`, `rattle/snek_plan`, `rattle/snek_schedule`, `rattle/snek_builds`, `rattle/snek_standing`): add `specs/Allows.antt` banning syscalls, thread spawns, and IO (`no_more` where allocation-free, `allocations` where `Vec`/`String` are constructed).

2. **Add `proofs/Guarantee.antt` (`main-guarantee` checked by `refl`) to permanent binaries:**
   - Following `$R/tests/programs/allowing/frugal/proofs/Guarantee.antt` and `$R/docs/THREAT_MODEL_DETAILS.md`, add `proofs/Guarantee.antt` asserting `main-guarantee {𝓁} ≡ ...` by `refl` (naming exact `may_panic`, `total`, `always`, and `limit` where applicable) to:
     - [`rattle/mir2llvm_wide`](/rattle/mir2llvm_wide) (locking `no_more`, `may_panic = false`, `total`),
     - [`rattle/lockdown/probe`](/rattle/lockdown/probe) and [`rattle/native_relay`](/rattle/native_relay) (locking `may_panic = false` and exact top-level claim), and
     - the four `snek_*` program binaries (`rattle/snek_ledger`, `rattle/snek_plan`, `rattle/snek_schedule`, `rattle/snek_standing`).
   - Verify with a negative control (temporarily loosening a crate's `Allows.antt` or `#![never_panics]`, confirming `just check` fails `Guarantee.antt`'s `refl`, then reverting).

3. **Regenerate MIR, docs, and verify:**
   - Because `specs/Allows.antt` changes `sources.sha256` without changing MIR semantics, run `just mir --upload` for every affected program, update crate `README.md` `<!-- proven -->` rows where claims tighten, run `just docs`, and pass `just ci` on Linux.
   - **Proven vs tested:** `Allows.antt` effect bounds (zero allocation / zero syscalls) and `Guarantee.antt` `main-guarantee` equality are **proven** by Rattle/AnTT on 64-bit MIR; `mir2rs`/`mir2llvm` translation, negative-control checks, and `just ci` execution are **tested only**.

## Related

- [Spike direct mir2llvm FFI trampolines over pre-proved ffi_runtime](/quest/m13/spike-direct-mir2llvm-ffi.md) - benefits from `ffi_runtime`'s proven zero-allocation hot paths under either glue architecture
- [Spike declarative crate-graph handoff making snek_runner the single proof planner](/quest/m12/spike-snek-runner-single-planner.md) - touches `snek_plan`; coordinate if PR `#650` is in flight
- [Build an experimental native x86-64 Rattle QUIC relay](/quest/m16/native-quic-relay.md) - adopts the same `Guarantee.antt` pattern for the full relay binary

## Hosts

- linux
- x86_64 - proves crates, checks `Guarantee.antt`, and uploads MIR
- aarch64 - verifies ARM64 proving parity and `just ci`
