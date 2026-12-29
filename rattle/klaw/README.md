# `klaw` model checker

<!-- proven -->
| Claim | How we know |
|---|---|
| [`klaw`](.), the pure-Rattle safety and fair-liveness model checker, is memory-safe, arithmetic-safe, free of out-of-bounds accesses and free of panics | **Proven** by Rattle for its 64-bit MIR |
| Safety searches, shortest counterexample traces, CSR graph construction, iterative Tarjan splitting and fair lasso extraction follow the contracts in the source | **Tested** by `klaw`'s unit tests and by the native `klaw` consumers |
<!-- /proven -->

`klaw` checks deterministic machines. A machine supplies its states, events, transitions, safety rules and fairness predicates. The crate walks reachable states, keeps a concrete representative for each key, reports safety witnesses and searches fair strongly connected components for liveness lassos. It has no dependencies outside Rattle's standard library.

Rattle's verdict covers the 64-bit MIR. The tests cover the temporal semantics, verdicts, counts, trace order and replay behavior. Allocation failure may abort, and a machine with an infinite state graph may not terminate.
