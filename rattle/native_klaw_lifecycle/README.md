# Native `klaw` lifecycle model

<!-- proven -->
| Claim | How we know |
|---|---|
| The locked worker's 64-bit MIR is memory-safe and free of panics, including the `native_relay::Shard` socket ownership model and `klaw` BFS/Tarjan-SCC core | **Proven** by native Rattle with the pinned `klaw`, `lockdown` and `native_relay/shard` crates |
| A fair worker reaches a closed state for both bounded peers, while an unfair timer-only lasso is reported | **Tested** by the native executable. The checker core and the worker's MIR are proven |
<!-- /proven -->

This is a native-only harness for the `native_relay` lifecycle boundary. It uses `Shard::open`, `receive` and `close` directly, and calls `lockdown::lock_down` before simulated peer input. `mir2rs` cannot translate the native Linux lockdown and thread/account boundary, so this crate has no `[rs]` backend.

## Validation

Rattle proves the 64-bit MIR of the harness and its dependencies, plus the native `klaw` BFS/Tarjan-SCC implementation. The finite state result, the fairness counterexample and the compiled executable are tested. The model checks bounded ownership, a rejected second datagram owner, slot retirement after EOF, and liveness under weak fairness.
