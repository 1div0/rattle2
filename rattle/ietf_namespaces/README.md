# Namespaces of moq-transport

<!-- proven -->
| Claim | How we know |
|---|---|
| [`ietf_namespaces`](#namespaces-of-moq-transport) keeps at most 256 active namespaces for either side of a session. Whenever a peer's stream has room left, that peer was told of each namespace that it asked for, and of none that isn't active. Once the application read all news, it knows exactly the peer's active ones | **Proven** by Rattle, about its 64-bit MIR, [in detail](#namespaces-of-moq-transport) |
| [Two sessions agree on namespaces](../moq_ietf_session/README.md#namespaces-and-offered-tracks) that come and go, also with `moq-net` | **Tested** |
<!-- /proven -->

PUBLISH_NAMESPACE and SUBSCRIBE_NAMESPACE of draft 23, in both directions, without IO. [`moq_ietf_session`](../moq_ietf_session/README.md#namespaces-and-offered-tracks) gives each part its stream.

- [`names`](src/names.rt) has what this side publishes, each once.
- [`listener`](src/listener.rt) answers a peer's SUBSCRIBE_NAMESPACE. It remembers what it told the peer rather than a queue of messages, so a peer that doesn't read costs nothing more, and never hears of a namespace that came and went meanwhile.
- [`claims`](src/claims.rt) has what the peer publishes. One namespace may come by several requests, and is active until the last of these ends. A stream's claims are the linear `Holds`, so whoever ends the stream has to give them back.
- [`listing`](src/listing.rt) hears the answers to our SUBSCRIBE_NAMESPACE, and [`talk`](src/talk.rt) has a request that stays open, ours or the peer's.
- [`desk`](src/desk.rt) counts the peer's PUBLISH_NAMESPACE requests, which stay for as long as it likes. A `Seat` is linear, so no place is lost.

| Claim | How we know |
|---|---|
| Every function ends, and none panics, overflows or reads out of bounds | **Proven** |
| `Names::add` takes a namespace only if it wasn't there, and changes no other. So we have no two active ones of the same name | **Proven** |
| After `Listener::pump`, either the stream has no room for a message of any size, or the peer was told of each namespace at or below its prefix, and of none that isn't active | **Proven** ([`Settled`](specs/Lib.antt)). That it hears of none outside its prefix, and that the messages say what `told` has, is **tested** |
| `Claims::next` gives a namespace only if the application believes otherwise, and says whether it is active now. `None` means that it knows all | **Proven** |
| At most 256 namespaces of the peer's are active, and a stream claims at most as many, each once. The ends that the application didn't read yet don't count, and are at most 256 more | **Proven** |
| A namespace stays active until the last claim to it ends | **Tested**. The proof is about each step's result, not about the count of claims |
| At most as many seats are taken as there are | **Proven** |

`Namespace` and `PublishNamespace` can carry the route of a relay. We send none and don't read the peer's.
