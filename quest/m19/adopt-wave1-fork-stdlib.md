# [S] Complete SHA-256 backend acceleration after fork pin

> **Status (2026-12-28):** The `kixel-ai/rattle` pin and Linux bundles are adopted. The shipped scalar SHA-256 implementation remains because the generic Rattle and hosted backends measured slower with the new operations. This quest stays open for the backend and runner work below.

## Goal

Enable SHA-NI or SHA2 in a shipped runner backend, adopt `core`'s exact `sha256_rounds` / `sha256_schedule` operations in [`rattle/sha256`](/rattle/sha256), prove their FIPS 180-4 equivalence, and measure a faster end-to-end [`snek_runner`](/rattle/snek_runner) compiler check on `x86_64` and `aarch64`.

The fork pin from [`kixel-ai/rattle#2`](https://github.com/kixel-ai/rattle/issues/2), its `x86_64-linux` and `aarch64-linux` bundles, and their `mir/sources.sha256` entries are already landed by this branch.

Non-goals: lowering or adopting uncalled ops (`carryless_mul`, bit ops), a 32-bit standard library, or `std::process`.

## Plan

- **Backend:** enable the target SHA feature in the shipped `mir2llvm` runner path, with an explicit target selection and no generic fallback that hides an unsupported feature.
- **SHA-256:** replace the scalar `rattle/sha256` loops with the fork operations once the backend is available, prove equivalence against FIPS 180-4, and regenerate all dependent MIR packages.
- **Measurement:** run five alternating A/B trials with matched compiler bytes and split states on both Linux architectures. Report medians, ranges, hardware evidence, and the runner's end-to-end contribution.
- **Verification:** Rattle proves the 64-bit MIR. Differential parity of `rattle/sha256`, the `mir2rs` / `mir2llvm` SHA-NI/SHA2 paths, and the runner is tested against Rattle's MIR interpreter. Full `just ci` is tested on `azure-arm` and `azure-x64`.

## Related

- [Let the native runner decide by default](https://github.com/kixel-ai/rattle2/pull/470) - checks the compiler with parallel SHA-256 readers in `snek_runner`

## Hosts

- `azure-arm` - ARM64 backend, MIR upload, and CI
- `azure-x64` - x86-64 backend and CI
