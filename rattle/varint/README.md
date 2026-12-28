# Varints for the translators

<!-- proven -->
| Claim | How we know |
|---|---|
| `varint`, which only exists to try the translators on, does what its contracts say, and each call ends | **Proven** by Rattle, about its MIR |
<!-- /proven -->

The varints of [`moq_coding`](../moq_coding), over an array and not a `Vec`. The translators' tests and [`just gc-bench`](../../docs/mir2wasmgc.md#sizes-and-times) use it, and nothing ships it.
