# [S] Fix track_engine/session_wants unresolved #469 bugs and IETF session #458 runtime bugs

## Goal

Fix all 6 verified unresolved CodeRabbit bugs from [`#469`](https://github.com/kixel-ai/rattle2/pull/469) in `track_engine`, `track_parts`, `session_wants`, and `rattle/moq_track/README.md` (plus the `Engine::fetch` wake bug) AND close the P1/P2 runtime protocol bugs from [`#458`](https://github.com/kixel-ai/rattle2/pull/458) in `moq_ietf_session` (`MAX_REQUEST_UPDATES` enforcement, premature `TooManyRequests` session kill, `heard_setup` guard, and admission ordering).

Non-goals: proving `PeerRequests` table ownership and queue `progress` in AnTT (owned by [`/quest/m11/moq-ietf-session/request-table-and-progress-proofs.md`](/quest/m11/moq-ietf-session/request-table-and-progress-proofs.md)) or proving `session_wants` / `moq_session` asked-range invariants (owned by [`/quest/m11/moq-lite-session/ranges-asked-proofs.md`](/quest/m11/moq-lite-session/ranges-asked-proofs.md)).

## Plan

1. **Fix all 6 verified `#469` bugs + `Engine::fetch` wake in `track_engine` / `track_parts` / `session_wants`**
   - **Leaked `Tail` waiters (`P1`):** call `self.untie(reader)` before `retune(it, end, budget, &mut self.woken)` in `Engine::start_live` ([`rattle/track_engine/src/answers.rt:179-181`](/rattle/track_engine/src/answers.rt#L179-L181)), matching `set_budget`/`set_end`/`ask` in `asks.rt:16,25,50`.
   - **Dropped initial `Event::Asked` (`P1`):** fix `Engine::set_answers` ([`rattle/track_engine/src/answers.rt:33`](/rattle/track_engine/src/answers.rt#L33)) + [`asks.rt:62-84`](/rattle/track_engine/src/asks.rt#L62-L84) so calling `set_answers(track, true)` before the first `Oldest`/`Time`/`Live { min: None }` reader arrives still queues `Event::Asked`.
   - **`began = 0` immediate gap wipeout (`P1`):** in `Timeline::land` ([`rattle/track_parts/src/timeline.rt:178-193`](/rattle/track_parts/src/timeline.rt#L178-L193)), initialize `self.began = now` on the first actual group landing (`self.newest == 0`) rather than only when `next == 0`, so `pass` before first landing never leaves `began = 0` for `lower` ([`timeline.rt:394-396`](/rattle/track_parts/src/timeline.rt#L394-L396)) and `fold`.
   - **`park_any` & `Engine::fetch` stranded waiters (`P2`):** wake `tail` (or `park_any` waiters) on late landings in [`rattle/track_parts/src/timeline.rt:174-183,609-612`](/rattle/track_parts/src/timeline.rt#L174-L183), covering `Engine::fetch` at [`rattle/track_engine/src/read.rt:519`](/rattle/track_engine/src/read.rt#L519).
   - **Pre-`Lite07` `Asked` rejection (`P2`):** reject pre-`Lite07` `Version` explicitly in `Asked::new`/`open` ([`rattle/session_wants/src/asked.rt:214,230,639-652`](/rattle/session_wants/src/asked.rt#L639-L652)) instead of failing later in `change` with bogus `Err(TooLarge)`.
   - **Skip-finality README accuracy (`P2`):** qualify [`rattle/moq_track/README.md`](/rattle/moq_track/README.md) line 35 for the 64-disjoint-skip eviction bound in [`rattle/track_parts/src/holes.rt:168-183`](/rattle/track_parts/src/holes.rt#L168-L183).

2. **Fix `#458` runtime protocol bugs in `moq_ietf_session`**
   - **Enforce `MAX_REQUEST_UPDATES = 16` in both directions (`P1`):** count incoming `SubscribeUpdate`s per request in `hear_update` ([`rattle/moq_ietf_session/src/hear.rt:609-641`](/rattle/moq_ietf_session/src/hear.rt#L609-L641)) against `MAX_REQUEST_UPDATES` ([`rattle/ietf_setup/src/setup.rt:8,14`](/rattle/ietf_setup/src/setup.rt#L8-L14)), and parse/enforce the peer's `option::MAX_REQUEST_UPDATES` in `hear_setup` ([`hear.rt:436-460`](/rattle/moq_ietf_session/src/hear.rt#L436-L460)) before sending outbound updates.
   - **Prevent premature `TooManyRequests` session kill (`P1`):** gate `Subscription::needs_update()` / `work_subscription` ([`rattle/moq_ietf_session/src/hear.rt:973-990`](/rattle/moq_ietf_session/src/hear.rt#L973-L990), [`rattle/ietf_tracks/src/subscribe.rt:184-191`](/rattle/ietf_tracks/src/subscribe.rt#L184-L191)) on `self.request.is_ready()` so updating `wish` while an in-flight `REQUEST_UPDATE` holds the final ID does not kill the session.
   - **Admission & setup ordering (`P2`):** because `SETUP` and request streams travel on separate QUIC streams and may legally arrive reordered (matching `Session::open` at [`rattle/moq_ietf_session/src/session.rt:246-286`](/rattle/moq_ietf_session/src/session.rt#L246-L286)), hold/buffer a request arriving while `!self.heard_setup` within existing stream/inbox bounds (do **not** fail with `ProtocolViolation`) and dispatch it once `SETUP` arrives, adding a reordered-stream test; avoid leaving dead `peer_requests` entries on immediate `refuse` ([`hear.rt:528-607`](/rattle/moq_ietf_session/src/hear.rt#L528-L607)); and validate `self.add(...)` before `self.requests.advance()` at [`rattle/moq_ietf_session/src/session.rt:283-285`](/rattle/moq_ietf_session/src/session.rt#L283-L285).

3. **Verification (proven vs tested)**
   - **Proven:** 64-bit Rattle MIR of `track_parts`, `track_engine`, `moq_track`, `session_wants`, `ietf_tracks`, and `moq_ietf_session` (`just mir --upload` on `x86_64` Linux).
   - **Tested only:** targeted unit/`klaw`/parity regression tests for each of the 9 bugs above (`start_live` close-reader leak, `set_answers` initial `Event::Asked`, `pass`-before-`land` gap preservation, `fetch` waking `wait_any`, pre-`Lite07` rejection, `MAX_REQUEST_UPDATES` inbound/outbound enforcement, in-flight final-ID `wish` update), `just parity`, and `just ci`.

## Hosts

- linux - proves updated Rattle crates and runs `just mir --upload` and `just ci`
- x86_64 - required for Rattle proofs

## Related

- [Prove `session_wants` / `moq_session` asked-range invariants](/quest/m11/moq-lite-session/ranges-asked-proofs.md) - sibling proof quest over `track_engine` and `session_wants`
- [Prove peer request ownership, bounds, and queue progress in the IETF session](/quest/m11/moq-ietf-session/request-table-and-progress-proofs.md) - sibling proof quest for `moq_ietf_session`
