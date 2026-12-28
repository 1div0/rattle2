# Rust target portability

<!-- proven -->
| Claim | How we know |
|---|---|
| Calls in `mir2rs_portability` end and its MIR has no undefined behavior | **Proven** by Rattle for its 64-bit MIR |
| Native slices, vector allocations, struct strides, enum payloads and integer and SIMD byte order survive translation | **Tested** against Rattle's interpreter and [independent Rust expectations](../../generated/mir2rs_portability/tests/layout.rs), including i686 and s390x in Miri |
<!-- /proven -->

This fixture exercises the [Rust translator](../../docs/mir2rs.md). Its interpreter cases call each export. The proof does not cover Rust, 32-bit layouts or big-endian execution.
