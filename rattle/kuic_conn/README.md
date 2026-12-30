# QUIC connection

<!-- proven -->
| Claim | How we know |
|---|---|
| [A QUIC connection](#quic-connection) on one path or several, from the handshake to its close, never panics whatever comes, stays closed once it is, and on each path sends no packet number twice and takes none twice | **Proven** by Rattle, about its MIR. That it does what `kuic` does is **tested**, [in detail](../kuic_connection/README.md#a-connection-for-rust) |
<!-- /proven -->

Six crates are a connection, from its first datagram to its end, on one path or [several](#several-paths). They port the rest of `connection/mod.rs`, `route.rs` and `multipath.rs`, at [`db25a88`](https://github.com/moq-dev/moq/tree/db25a8857684861cefd2bdd681d4ec310fd9c46d/rs/kuic):

| Crate | Holds |
|---|---|
| [`kuic_life`](../kuic_life) | When a connection ends, why, and how often it says so |
| [`kuic_handshake`](../kuic_handshake) | What it asks of TLS, the peer's transport parameters, and the packets that no key protects |
| [`kuic_route`](../kuic_route) | A path with its connection IDs: how its address is validated, and how it moves |
| [`kuic_core`](../kuic_core) | The paths, the keys and the life together, with what always holds of them |
| [`kuic_multipath`](../kuic_multipath) | What only several paths need: how one opens, has the data, and ends |
| [`kuic_conn`](.) | The connection, with its streams, settings and events |

It does no IO. Its caller gives it datagrams and the time, and asks what to send and when to call again:

```rust
let mut it = Connection::new(start, config, session, random, tokens, controllers);
it.on_datagram(path, &mut bytes, arrived);
while let Some(sent) = it.transmit(now, 10, &mut out) {
    socket(sent.socket).send(sent.transmit.remote, &out, sent.transmit.segment);
}
if is_due(it.next_timeout(), now) {
    it.on_timeout(now);
}
while let Some(event) = it.next_event() { act(event) }
```

| | |
|---|---|
| **No panic, overflow or index out of bounds** (`#![never_panics]`) on any datagram, and each call ends (`#![total]`), for a 32-bit and a 64-bit `usize`, and any TLS session, cipher, congestion controller, and source of tokens and random numbers that do so | **Proven** |
| **A closed connection stays closed,** for the first reason. No call forgets a number of the peer's that came on any path, also once the path is gone, so with [`at_most_once`](../kuic_packets_in/lemmas/Once.antt) it acts on no packet twice ([`Lasts`](../kuic_core/specs/Calls.antt)) | **Proven** for each call |
| **Between any two calls** ([`Core`](../kuic_core/src/core.rt)), of each path: its timer of loss detection is set whenever a packet may need a probe, no key sealed a number that it is still to send, and none of those is in flight. No two paths have the same number, and no key sealed anything for one that is still to be opened | **Proven** as invariants |
| **All that a path ever sent has a history** ([`history`](../kuic_core/lemmas/Once.antt)): no number was sent twice, and each packet left flight once or is still in it | **Proven** |
| **Only a packet with a number that is new on its path, that a key opened, puts off the end of an idle connection,** or makes a closed one answer. The one Retry that a client takes also puts it off ([`Heard`](specs/Steps.antt)) | **Proven** for each datagram |
| **Packets that no key protects** can end the handshake of a client that heard nothing of its server yet, with a Version Negotiation, or start it again, with a Retry. After that they change nothing ([`plain`](src/shake.rt), [`Refuses` and `Retries`](../kuic_handshake/specs/Plain.antt)) | **Proven**, up to who sent them, which nobody can tell |
| **What may end it:** a packet that a key opened ends it only by a fault, or by the peer's own close, and one that is dropped never does ([`Ends`](specs/Steps.antt)) | **Proven** |
| **`next_timeout` is the first of all deadlines,** and `on_timeout` leaves none of the connection's own end due. That the streams name their deadline right isn't stated | **Proven** |
| **A closed connection that owes no close sends nothing.** It answers the 1st, 2nd, 4th, 8th packet and so on ([`Answers`](../kuic_life/src/answers.rt)) | **Proven** |
| Two of them finish a handshake, move, change keys and IDs, deliver every byte of their streams, and close, over a network that loses, repeats, reorders and damages datagrams, while a stranger sends too | **Tested** by [`just kuic-packets`](../kuic_packets.sh) with toy keys and a toy TLS, on 6,000 random pairs in an unproved build, and on fewer in Rattle's interpreter. [Scenes](../kuic_packets_script/src/lives.rt) that we read one by one show the Retry, the Version Negotiation, the timeouts, the close and the reset |
| It gets on: a frame does what it says, an ACK or a handshake message goes out in time, and a lost packet is sent again | No contract says so. The same script **tests** it |
| It works with a real TLS, does what `kuic` does, and gets every byte across whatever is lost | **Tested** on the Rust translation in [`kuic_connection`](../kuic_connection/README.md#a-connection-for-rust) |

**Where the RFCs leave little room, it does this:**

- **A Version Negotiation counts only for a client that heard nothing else,** if both IDs are what it sent, and its list is whole, not empty, and lacks the client's version (RFC 9000, sections 6.2 and 17.2.1).
- **A Retry counts once,** only for a client, before any other packet of the server's, with another ID, a token, and the right tag (section 17.2.5). The numbers go on after it, and what went before counts as neither acknowledged nor lost (RFC 9002, section 6.3).
- **Each Initial and Handshake packet has to have the source ID of the first** (section 7.2). Another is dropped, and doesn't put off the end.
- **A packet of a datagram is dropped if it's to another ID than the first one** (section 12.2).
- **Closing** (section 10.2)**:** it answers only packets that a key opened, and starts to drain by the peer's close or its stateless reset. Either way it's over after three probe timeouts at most, and that deadline never moves. The peer's idle timeout doesn't shorten it. If the caller says that nothing reaches the peer, a handshake is over at once, and a connection goes on.
- **At the integrity limit of its keys** it closes with AEAD_LIMIT_REACHED (RFC 9001, section 6.6).

### QUIC early data

Use `Endpoint::enable_zero_rtt()` on the server and a TLS provider that supports tickets on both ends. Only enable this for operations that are safe to replay. The provider owns the ticket store and must reject early data before the handshake if its remembered transport limits no longer apply. The [rustls test provider](../../native/src/tls.rs) opts in with `Identity::resumable()`.

**Enable both or neither.** `Endpoint::enable_zero_rtt()` decides whether the server reads 0-RTT packets, and `Identity::resumable()` whether its TLS accepts early data. Nothing checks that they agree, as an endpoint never sees the TLS session:

| Endpoint | TLS | What happens |
|---|---|---|
| Enabled | Resumable | Early data is delivered |
| Enabled | Not resumable | There are no tickets, so no client sends any |
| Not enabled | Resumable | **Avoid this.** TLS tells the client that its early data was accepted, but [`join`](../kuic_endpoint/src/endpoint.rt) has the connection ignore each 0-RTT packet. The client sends its streams again only once it finds the packets lost, and its early DATAGRAMs are gone |

To keep tickets but refuse early data, have TLS do so: call `Session::reject_early_data()` on the server's session before it reads anything.

A client can use the ticket's stream and DATAGRAM grants before it receives the server's first flight. Only a known destination can receive a separate early packet at the endpoint. One in front of the Initial that starts an attempt, in the same datagram and to the same ID, stays with that attempt. An existing connection can buffer up to four unopened packets of at most 65,535 bytes each, including ones that overtake the Initial. The server delivers early data only after TLS accepts it and retains its 0-RTT receive key until an authenticated 1-RTT packet arrives. On rejection the client queues reliable data for 1-RTT again. It never retransmits a DATAGRAM. Fresh limits are checked against remembered grants only when early data was accepted. After rejection the client continues with the fresh limits and closes only if an already-open stream or written bytes exceed them. That is INTERNAL_ERROR, since a server may reject early data and grant less.

A 0-RTT packet may come late, or be a replay, also after the handshake. So it may have only [the frames that RFC 9000's table 3 allows](../kuic_packets_in/README.md#quic-receiving), and it never moves the path, whatever address it comes from.

The 64-bit MIR proof covers unique packet numbers per linear sealing key, the buffer bounds, retirement of the client's early key, which frames 0-RTT may have, and removal of rejected packets from flight without resetting packet numbers. The provider must supply fresh keys. That 0-RTT moves no path, the coalesced Initial, ticket handling, the translation and delivery of retransmissions are not proven, but [tested](../../generated/kuic_connection/tests/endpoints/early.rs). The pinned `kuic` disables early data, so the comparison covers the default behavior. [Resumption tests](../../generated/kuic_connection/tests/endpoints/tls.rs) exercise accepted and rejected tickets with rustls.

## Several paths

If both ends allow it with `max_paths`, a client opens more paths ([RFC 10069](https://www.rfc-editor.org/rfc/rfc10069)), each with IDs, packet numbers, a controller and timers of its own. One path at a time has the connection's data: the best that answers, is validated, and that neither end calls a backup. The others show that they are alive. A path that goes silent hands on what it has in flight, and one that stays so for the idle timeout is abandoned, unless none can take over.

- **[`Core`](../kuic_core/src/core.rt) has one path in use,** and the others in a list. So all that is said of a path above is said once, of the one in use, and holds of the others as they were left. A connection with one path has an empty list, and nothing of [`kuic_multipath`](../kuic_multipath) runs.
- **A path that the peer opens** is only there once a key opened its first packet. That is tried on a copy, so a forged one leaves no state and takes no random number.
- **A path's number is spent once** ([`Ledger`](../kuic_core/src/ledger.rt)), so the nonces of a path that is gone never come again. **Proven.**
- **Which path has the data, and that another takes over,** is **tested** alone in [`kuic_connection`](../kuic_connection/README.md#a-connection-for-rust), and no contract says it.
