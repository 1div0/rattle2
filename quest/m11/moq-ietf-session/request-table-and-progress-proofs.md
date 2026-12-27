# [M] Prove peer request ownership, bounds, and queue progress in the IETF session

## Goal

Encapsulate and prove the IETF session's peer request table invariants (parity, `< 2^62`, out-of-order cross-stream admission, per-stream strictly increasing updates, active-ID uniqueness across live streams, peer bidirectional stream-share capacity bound, failed-claim preservation, single-entry update replacement, and entry release on every stream-retirement path) and sans-IO request-queue `progress` contracts in 64-bit Rattle MIR, cross-checked against the interpreter, translated endpoints, `klaw`, and `moq-net` wire interop, without altering PR #458's runtime semantics or proving liveness via timeouts or peer assumptions.

Non-goals: redesigning `moq_ietf_session`'s runtime behavior beyond what encapsulation requires, retroactively claiming translation/interop tests are MIR proofs, or porting `PUBLISH`/namespaces/datagrams/`FETCH` (tracked in sibling quests).

## Plan

Preserve PR #458's tested/runtime boundary while moving peer request ownership, capacity accounting, and request-queue progress from tested to proven in 64-bit Rattle MIR.

1. **Encapsulate `PeerRequests` with ghost invariants in `rattle/ietf_requests`**
   - Decided 2026-12-27 (afk, /quest-afk): Factor the bare `peer_requests: BTreeMap<u64, u64>` out of [`rattle/moq_ietf_session`](/rattle/moq_ietf_session) (currently 2,251 LOC across `src/*.rt`, with `peer_requests` at [`rattle/moq_ietf_session/src/session.rt:91`](/rattle/moq_ietf_session/src/session.rt#L91) and `claim_peer`/`claim_update` at [`rattle/moq_ietf_session/src/hear.rt:483-517`](/rattle/moq_ietf_session/src/hear.rt#L483-L517)) into an encapsulated `PeerRequests` type with ghost invariants inside [`rattle/ietf_requests`](/rattle/ietf_requests) (currently 65 LOC). Keeping the state model and proofs in `ietf_requests` keeps crate sizes near ~1,000 LOC and makes the proven table reusable by [`namespaces-and-publish.md`](/quest/m11/moq-ietf-session/namespaces-and-publish.md), [`subscribe-and-datagrams.md`](/quest/m11/moq-ietf-session/subscribe-and-datagrams.md), and [`fetch.md`](/quest/m11/moq-ietf-session/fetch.md). (Alternatives rejected: adding the full AnTT proof directly into `moq_ietf_session`, which bloats an already >2,100 LOC crate and forces sibling quests to duplicate or re-prove table invariants.)

2. **Define and prove the `PeerRequests` state model and transitions in AnTT**
   - Decided 2026-12-27 (afk, /quest-afk): Define one AnTT state model for `PeerRequests` first, then prove its operations (`new`, `claim`, `update`, `retire`) against that invariant:
     - Every stored entry has the peer's parity and is `< REQUESTS_END` (`2^62`).
     - Out-of-order arrivals across distinct streams are admitted.
     - Active request IDs are unique across all live streams (`stream_a != stream_b -> id_a != id_b`).
     - Table size is bounded by the peer bidirectional stream share (`len <= share`).
     - `claim` rejects invalid parity/`>= 2^62`, collisions with any live stream's current ID, or full capacity, and on failure leaves the entire map unchanged (preserving existing ownership).
     - `update` requires an existing entry for the owning stream, requires `new_id > previous` (strictly increasing per stream) with peer parity, `< 2^62`, and no collision with another live stream's current ID, replaces only that stream's entry without changing any other stream's entry or total size, and on failure leaves the map unchanged.
     - `retire` removes only the retired stream's entry, decreasing count when present and preserving all other entries.
   - Tie `Session::Whole` in [`rattle/moq_ietf_session/specs/Lib.antt`](/rattle/moq_ietf_session/specs/Lib.antt) to `PeerRequests` and `streams` so the two peer-entry release points — `forget` ([`session.rt:417`](/rattle/moq_ietf_session/src/session.rt#L417)) and `close` ([`session.rt:364`](/rattle/moq_ietf_session/src/session.rt#L364)) — prove entry release with no leaked slots (note that `fail` at [`session.rt:488`](/rattle/moq_ietf_session/src/session.rt#L488) only sets `closing`, `refuse` at [`hear.rt:586`](/rattle/moq_ietf_session/src/hear.rt#L586) only transitions the role to `Role::Over` without muting, and `unsubscribe` at [`session.rt:299`](/rattle/moq_ietf_session/src/session.rt#L299) acts on our own subscription, which has no peer entry). For the refused-track and invalid-filter paths in `hear_request` ([`rattle/moq_ietf_session/src/hear.rt:549-558`](/rattle/moq_ietf_session/src/hear.rt#L549-L558)), where `claim_peer` runs before `refuse(id, NotFound)` / `refuse(id, INVALID_FILTER)`, state and prove the release conditionally under PR #458's frozen runtime semantics: the entry remains bound to that stream while its receive half is still open (`!is_deaf` in [`rattle/session_streams/src/stream.rt:190`](/rattle/session_streams/src/stream.rt#L190)), and is guaranteed to be released once `Stream::is_over` holds and `Due::Over` drives `forget` (or when `close` tears down the session) — without modifying `refuse` or assuming the peer sends `FIN`/`RESET`.

3. **State and prove sans-IO request-queue `progress` contracts**
   - Decided 2026-12-27 (afk, /quest-afk): State and prove sans-IO `progress` contracts for the request/update queue in `moq_ietf_session` (and `ietf_tracks` where owned) distinguishing (a) nothing owed (drained/idle), (b) blocked on transport write room (waiting for `wrote`/backpressure), and (c) waiting on peer input or answer. Where the contract covers full publication/subscription progress beyond the `REQUEST_UPDATE` queue, include explicit states for (d) waiting on local stream capacity or active group streams (`Publication::pump` returning `Crowded` or `Idle` while `live() > 0` in [`rattle/ietf_tracks/src/publish.rt:181`](/rattle/ietf_tracks/src/publish.rt#L181)) and (e) waiting on the session's own grace timer (`Subscription::settled`). Never prove liveness via a timeout or by assuming the peer eventually writes. (Alternatives rejected: timeout-based liveness or peer-fairness axioms, which violate sans-IO protocol discipline; an incomplete three-state contract over `Publication::pump` that cannot discharge `Crowded`/`live() > 0`.)

4. **Cross-check, update docs, and upload MIR**
   - Add/extend bounded interpreter cases ([`rattle/moq_ietf_session/src/cases.rt`](/rattle/moq_ietf_session/src/cases.rt)), translated endpoint tests (`just test moq_ietf_session --target debug,release,asan,miri`), `klaw` scenes ([`generated/moq_ietf_session/tests/model.rs`](/generated/moq_ietf_session/tests/model.rs)) covering capacity exhaustion followed by reuse and interleaved updates across streams, and wire interop (`just parity moq_ietf_session`) on the exact same revision, keeping bounded test witnesses for any behavior outside the MIR model.
   - Update [`rattle/moq_ietf_session/README.md`](/rattle/moq_ietf_session/README.md), update the `ietf: setup, requests and their updates` row in [`rattle/PORTING.md`](/rattle/PORTING.md#6-session-drivers) (line 283, which links issue #534 as remaining work), and run `just docs` to move the newly proven peer-request and queue-progress claims from tested to **Proven** (about 64-bit Rattle MIR only), while keeping `mir2rs` translation, `klaw` exploration, and `moq-net` wire interop explicitly **Tested**.
   - Run `just mir --upload ietf_requests moq_ietf_session sessions_c` and `nix develop --command quest gate just ci` on `x86_64` Linux.
   - **Trust base:** Rattle proves 64-bit MIR only; `mir2rs`, `klaw`, ASan/Miri, and `moq-net` wire interop remain tested only.

## Required

- [Retire `kodecs_h265` and `rbsp` shadow ports after `kodecs` graduation](/quest/m9/graduate/retire-kodecs-h265.md) - new feature/proof expansion in `m11` is paused until the first two graduations retire (Decided 2026-12-27)

## Waiting

- moq-dev/moq: [Graduate moq_auth from rattle2 as native Rattle](https://github.com/moq-dev/moq/issues/13783) lands and `retire-moq-auth` retires the shadow port (new `m11` feature/proof expansion paused until the first two graduations retire; Decided 2026-12-27). Check that `moq-dev/moq#13783` is closed and `rattle/moq_auth` is deleted.

## Hosts

- linux - proving Rattle/AnTT contracts and running `just mir --upload` require `x86_64` Linux
- x86_64

## Closes

- https://github.com/kixel-ai/rattle2/issues/534

## Related

- [Retire `moq_auth` shadow port after `moq` graduation](/quest/m14/retire-moq-auth.md) - second graduation gating `m11` expansion
- [namespaces-and-publish.md](/quest/m11/moq-ietf-session/namespaces-and-publish.md) - reuses `ietf_requests` `PeerRequests`
- [subscribe-and-datagrams.md](/quest/m11/moq-ietf-session/subscribe-and-datagrams.md) - reuses `ietf_requests` `PeerRequests`
- [fetch.md](/quest/m11/moq-ietf-session/fetch.md) - reuses `ietf_requests` `PeerRequests`
- [ranges-asked-proofs.md](/quest/m11/moq-lite-session/ranges-asked-proofs.md) - parallel session proof quest in `moq-lite`
