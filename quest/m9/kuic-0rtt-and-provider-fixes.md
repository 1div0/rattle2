# [S] Fix QUIC 0-RTT frame/migration RFC violations, proof claims, and native provider entropy/key hygiene

## Goal

Fix the verified P1/P2 bugs from [`#475`](https://github.com/kixel-ai/rattle2/pull/475), [`#446`](https://github.com/kixel-ai/rattle2/pull/446), and [`#441`](https://github.com/kixel-ai/rattle2/pull/441): push 0-RTT allowed-frame filtering into `kuic_packets_in`'s proven `Frames.antt` (rejecting all RFC 10069 multipath frames alongside the already-excluded RFC 9000 Table 3 frames in 0-RTT while keeping RFC 9000-permitted `0x1d` application close), forbid 0-RTT connection migration, correct stale/overclaimed `**Proven**` text in `kuic_packets_in/README.md`, fix single-draw rejection sampling permanently poisoning native QUIC `Connection`, and wipe derived reset keys / failed token buffers in `native/src/provider.rs`.

Non-goals: adding new QUIC protocol features, redesigning `native_kuic_provider`'s owned `Keeper` architecture, or assembling the experimental native QUIC relay ([`/quest/m16/native-quic-relay.md`](/quest/m16/native-quic-relay.md)).

## Plan

1. **Move 0-RTT RFC 9000 Table 3 + multipath frame filtering into proven `kuic_packets_in` & forbid 0-RTT migration (`#475`)**
   - Extend `Rules` and `specs/Frames.antt` in [`rattle/kuic_packets_in`](/rattle/kuic_packets_in) to enforce the 0-RTT frame allowlist directly (proving the RFC 9000 Table 3 exclusions — `ACK`, `CRYPTO`, `PATH_RESPONSE`, `HANDSHAKE_DONE`, `NEW_TOKEN`, `ACK_FREQUENCY`, `IMMEDIATE_ACK`, `OBSERVED_ADDRESS` — plus all RFC 10069 multipath frames `PathAck`, `PathAbandon`, `PathStatus`, `MaxPathId`, `PathsBlocked`, `PathCidsBlocked` are rejected with `PROTOCOL_VIOLATION` in 0-RTT even after handshake completes and `rules.multipath = true` while server `zero_rtt` keys remain installed; keep `Frame::Close(Close::Application(_))` `0x1d` permitted in 0-RTT per RFC 9000 Table 3 `01`). Remove or back up the incomplete ad-hoc arm at [`rattle/kuic_conn/src/hear.rt:391-404`](/rattle/kuic_conn/src/hear.rt#L391-L404).
   - Guard `self.migrate(now, &arrived)` with `!early` at [`rattle/kuic_conn/src/hear.rt:415-416`](/rattle/kuic_conn/src/hear.rt#L415-L416) so a reordered/replayed 0-RTT packet can never trigger connection migration (RFC 9000 §9.3).
   - Fix [`rattle/kuic_packets_in/README.md`](/rattle/kuic_packets_in/README.md) lines 27, 30, and 44 so it accurately reflects server 0-RTT unopened-packet buffering (`open.rt:118`, `specs/Open.antt:145`) and the now-proven 0-RTT Table 3 frame rules.

2. **Close 0-RTT edge bugs (`#475`)**
   - In [`rattle/kuic_endpoint/src/endpoint.rt:387-413`](/rattle/kuic_endpoint/src/endpoint.rt#L387-L413), handle coalesced `[0-RTT, Initial]` datagrams for unknown CIDs when `zero_rtt == true` by advancing to the coalesced `Initial` rather than dropping the whole datagram.
   - In [`native/src/tls.rs:199-206,252-258`](/native/src/tls.rs#L199-L258), allow server `early_data_accepted()` to report after ClientHello even when neither SNI nor ALPN is present.
   - Revisit [`rattle/kuic_conn/src/shake.rt:269-271`](/rattle/kuic_conn/src/shake.rt#L269-L271) (`STREAM_LIMIT_ERROR`/`INTERNAL_ERROR` instead of blaming a legal server 0-RTT rejection with `FLOW_CONTROL_ERROR`), and explicitly document the `Endpoint::enable_zero_rtt()` / `Identity::resumable()` pairing requirement in [`rattle/kuic_conn/README.md`](/rattle/kuic_conn/README.md) line 60 (or have `Endpoint::join` invoke `reject_early_data()` when 0-RTT is disabled).

3. **Fix native QUIC provider rejection sampling & key wiping (`#446`/`#441`)**
   - In [`native/src/provider.rs:43-60`](/native/src/provider.rs#L43-L60), loop on unbiased-modulo rejection (matching [`generated/kuic_tls.rs:175-182`](/generated/kuic_tls.rs#L175-L182)) so rejection sampling never returns `false` and permanently latches `self.failed = true` in [`rattle/native_kuic_provider/src/connection.rt:152-158`](/rattle/native_kuic_provider/src/connection.rt#L152-L158).
   - Call `wipe` on the 32-byte HKDF-derived reset key stack buffer in `Keeper::new` ([`native/src/provider.rs:82-88`](/native/src/provider.rs#L82-L88)) and wipe `bytes` on `seal_token` failure ([`provider.rs:127-138`](/native/src/provider.rs#L127-L138)).
   - Seal `NEW_TOKEN`s on demand (or document the initial-IP/creation-time limit explicitly) at [`rattle/native_kuic_provider/src/connection.rt:186-189`](/rattle/native_kuic_provider/src/connection.rt#L186-L189).

4. **Verification (proven vs tested)**
   - **Proven:** 64-bit Rattle MIR of `kuic_packets_in`, `kuic_conn`, `kuic_endpoint`, `kuic_connection`, and `native_kuic_provider` (`just mir --upload`), including the new `Frames.antt` 0-RTT frame allowlist proof.
   - **Tested only:** regression tests for `PATH_ACK`/multipath rejection inside 0-RTT (and continued acceptance of RFC 9000 `0x1d` in 0-RTT), reordered 0-RTT migration rejection, coalesced `[0-RTT, Initial]` unknown-CID acceptance, native provider random-loop/key-wipe tests, `just parity`, and `just ci`.

## Hosts

- linux - proves updated `kuic_*` crates with Rattle and runs `just mir --upload` and `just ci`
- x86_64 - required for Rattle proofs and native provider checks
