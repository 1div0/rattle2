# The rest of moq-net, media and the relay, sans IO and proven

## Goal

Native Rattle does all that `moq-net` decides, from tracks to sessions, and what the media, JSON and relay crates decide on top. Rust and JavaScript could then run the same core, and only sockets, clocks, keys, HTTP and `serde` stay outside.

## Plan

- Build on the single-owner [track engine](/rattle/moq_track/README.md#tracks) and not on `moq-net`'s shared state and locks. Each new part takes `&mut self` and gives events.
- Tracks come first, then routes and resuming. [One path of a session](/rattle/moq_session/README.md#sessions) and its announcements are done, and [settle how to split the drivers](/rattle/PORTING.md#6-session-drivers). Media, JSON, the relay and codecs need none of these.
- `moq`'s 0.23 changes origins, so port what is on `main` when a quest starts, and pin it. Of `lite`, port only version 07 for now, though `moq-net` keeps the older ones for clients that are deployed.
- `moq` plans to retire the handwritten `js/net` for Rust compiled to WebAssembly. So one core for both means that build or [the WebAssembly of `mir2wasmgc`](/quest/m14/README.md), and no port of `js/net` itself.

## Required

- [Retire `kodecs_h265` and `rbsp` shadow ports after `kodecs` graduation](/quest/m9/graduate/retire-kodecs-h265.md) - new `m11` feature/proof expansion is paused until the first two graduations retire (Decided 2026-12-27; in-flight PRs `#533`/`#536` may finish, and P1 bug fixes for already-merged code live in `m9`)

## Waiting

- moq-dev/moq: [Graduate moq_auth from rattle2 as native Rattle](https://github.com/moq-dev/moq/issues/13783) lands and [`retire-moq-auth`](/quest/m14/retire-moq-auth.md) deletes `rattle/moq_auth` here (`m11` cannot list an `m14` quest under `Required` per milestone ordering, so verify both that `moq-dev/moq#13783` is closed AND that `rattle/moq_auth` is deleted before clearing this wait; Decided 2026-12-27).

## Related

- [Retire `moq_auth` shadow port after `moq` graduation](/quest/m14/retire-moq-auth.md) - second graduation gating `m11` feature expansion
