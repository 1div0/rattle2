# SHA-256

<!-- proven -->
| Claim | How we know |
|---|---|
| [`sha256`](src/lib.rt) and its `initial`, `compress` and `bytes` functions return the values in [their specification](specs/Lib.antt) | **Proven** by Rattle, about their 64-bit MIR |
<!-- /proven -->

`sha256` takes ownership of the message and pads it in place. To process whole blocks, start with `initial()`, pass the state and a borrowed 64-byte block to `compress` for each block, then call `bytes` to serialize the state. Callers using these three functions supply the padding and the original message length themselves.

[The native runner](../snek_runner/README.md) uses those functions to check the compiler in parallel. The [runner tests](../test_runner.sh) exercise the file reads and checks across block ranges. The proof above covers the functions' contracts. It does not establish that the runner read the intended file or split it correctly.
