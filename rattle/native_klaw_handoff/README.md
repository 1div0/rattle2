# Native `klaw` handoff models

<!-- proven -->
| Claim | How we know |
|---|---|
| `native_klaw_handoff`'s 64-bit MIR is memory-safe, arithmetic-safe and free of panics, including its BFS and fair Tarjan-SCC calls over the real `moq_handoff` relay values | **Proven** by native Rattle with the pinned `klaw` core and the `moq_handoff` contracts |
| The native machine covers the same five bounded handoff configurations as `generated/moq_relay/tests/handoff.rs`, with the same reachable-state counts | **Tested** by the native executable and Rust `klaw` test, with matching counts shown below |
| The native machine finds the same planted safety failures and shortest traces for `BothClose`, `TookEarly` and `ExitsMidway`. `ServesSome` is rejected by `Arriving::finish` on both sides | **Tested** by differential model runs |
<!-- /proven -->

The model is a direct `.rt` implementation of the Rust handoff machine. It stores `Giver`, `Arriving` and `Taker` from [`moq_handoff`](../moq_handoff/src/lib.rt) directly. There is no translated Rust wrapper.

## Validation

Rattle proves the 64-bit MIR of the production `.rt` relay crates and the native `klaw` BFS/Tarjan-SCC implementation. It does not prove the Rust translator, the Rust `klaw` executable, the finite model's coverage claims or the equality of two implementations. Those are tested by compiled native and Rust executables.

For the bounded handoff cases, native Rattle and Rust `klaw` report these identical BFS statistics.

| Starts | Kills | Distinct | Generated | Depth | Queue | Refused | Quiet |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 0 | 82 | 158 | 11 | 14 | 908 | 18 |
| 1 | 1 | 220 | 436 | 12 | 39 | 2424 | 57 |
| 1 | 2 | 242 | 552 | 12 | 42 | 2594 | 52 |
| 2 | 1 | 720 | 1488 | 20 | 78 | 7872 | 143 |
| 3 | 2 | 2578 | 6082 | 23 | 250 | 27432 | 408 |

The bounded state model is a test oracle. It does not extend Rattle's MIR theorem to unbounded schedules or to Rust code. The native model's `ServesSome` lasso is `[Connect, Send, Receive, Serve, See]` under both fairness modes. The Rust model's `Arriving::finish` behavior is the reference for that result.

Timing 100 executions of each prebuilt search on `desktop` took 0.57 seconds for native Rattle and 0.76 seconds for Rust `klaw` (5.7 ms and 7.6 ms per search, including process startup and excluding compilation). This local measurement is tested evidence, not a proof or a release benchmark.
