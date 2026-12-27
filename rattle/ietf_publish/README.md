# Tracks that a publisher offers

<!-- proven -->
| Claim | How we know |
|---|---|
| [`ietf_publish`](#tracks-that-a-publisher-offers) offers at most 256 tracks. Once a list of tracks rests while its stream has room, the peer heard of every track that it asked for. A skipped track is never overwritten before the application took it | **Proven** by Rattle, about its 64-bit MIR, [in detail](#tracks-that-a-publisher-offers) |
| [A track that is offered and taken](../moq_ietf_session/README.md#namespaces-and-offered-tracks) comes whole from where it was resumed | **Tested**, and with `moq-net` only where it subscribes |
<!-- /proven -->

SUBSCRIBE_TRACKS, PUBLISH and PUBLISH_SKIPPED of draft 23, in both directions, without IO. [`moq_ietf_session`](../moq_ietf_session/README.md#namespaces-and-offered-tracks) gives each part its stream.

- [`offers`](src/offers.rt) has the tracks that this side publishes. Each has a serial that only grows.
- [`lister`](src/lister.rt) answers a peer's SUBSCRIBE_TRACKS. It keeps the next serial and no list, and tells the peer of one track at a time: by a [`proposal`](src/proposal.rt) on a stream of its own, or by PUBLISH_SKIPPED if the session can spare none.
- [`listing`](src/listing.rt) is our SUBSCRIBE_TRACKS. It holds one skipped track until the application takes it, and reads nothing meanwhile, so the transport holds the peer back.
- [`offered`](src/offered.rt) is a peer's PUBLISH until the application takes the track, which makes a [`Subscription`](../ietf_tracks/src/subscribe.rt) of it, or declines.

| Claim | How we know |
|---|---|
| Every function ends, and none panics, overflows or reads out of bounds | **Proven** |
| `Lister::step` rests with room on its stream only if no track at or below the prefix has a serial that the peer hasn't heard of | **Proven** ([`IsThrough`](specs/Lib.antt)) |
| Each step that tells of a track moves on, so no list goes on forever | **Proven** |
| `Listing::hear` is never called while a skipped track is held, and `More` means that there is one | **Proven** |
| No two offers have the same name | **Tested**. `add` looks for the name, and no contract says so |

**What it can't do.** We ask for paused tracks only and resume one with a REQUEST_UPDATE once it is taken, so groups that end before the publisher hears of that don't come. A PUBLISH that would send at once, or that names a range, is refused as `NOT_SUPPORTED`. Our codec drops the priority and the filters of a peer's SUBSCRIBE_TRACKS, so they have no effect.
