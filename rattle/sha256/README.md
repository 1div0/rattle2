# SHA-256

<!-- proven -->
| Claim | How we know |
|---|---|
| [`sha256`](src/lib.rt) and its `initial`, `compress` and `bytes` functions return the values in [their specification](specs/Lib.antt) | **Proven** by Rattle, about their 64-bit MIR |
<!-- /proven -->

`sha256` takes ownership of the message and pads it in place. To process whole blocks, start with `initial()`, pass the state and a borrowed 64-byte block to `compress` for each block, then call `bytes` to serialize the state. Callers using these three functions supply the padding and the original message length themselves.

[The native runner](../snek_runner/README.md) uses those functions to check the compiler in parallel. The [runner tests](../test_runner.sh) exercise the file reads and checks across block ranges. The proof above covers the functions' contracts. It does not establish that the runner read the intended file or split it correctly.

## Compiler hashing

The new operations reduce the MIR loop to four rounds and four schedule words per call. `mir2llvm` lowers those calls to SHA-NI on x86-64 or SHA2 on ARM64 only when the target features are enabled. Rattle's pinned x86-64-v3 backend has no SHA instructions, so its generic lowering is a separate case.

On 2026-12-28, the old scalar runner and the runner from this change hashed the same pinned compiler with the same seven saved block-boundary states. Each row has five alternating A/B trials, one warmup per trial, and one measured process invocation from `hyperfine`, gated with `quest gate`. The command checked the runner's `confirm` response and exit status for every trial.

| Host and CPU feature | Scalar median (range) | SIMD median (range) | Change |
|---|---:|---:|---:|
| x86-64 Linux, Intel Core Ultra 7 270K Plus, `sha_ni` present, generic Rattle backend | 69.1 ms (67.0–73.0) | 121.0 ms (119.4–131.8) | 1.75× slower |
| ARM64 Linux, Neoverse-V3, `sha2` present, generic hosted backend | 83.0 ms (81.8–84.6) | 98.6 ms (98.3–102.9) | 1.19× slower |

These measurements include process startup, the seven-way compiler read, SHA-256, and the runner's sealed response. They are a latency check for the end-to-end runner confirmation path, not a proof or a constant-time result. The generic backends do not expose the host SHA instructions in this path. The hardware lowering and its parity with the MIR interpreter remain tested by the `mir2llvm` and CI suites.
