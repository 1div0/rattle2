# [M] Port IETF moq-transport full SUBSCRIBE, TRACK_STATUS, late subgroups, and datagrams

## Goal

Extend [`rattle/moq_ietf_session`](/rattle/moq_ietf_session) and [`rattle/ietf_tracks`](/rattle/ietf_tracks) with full `SUBSCRIBE` / `SUBSCRIBE_OK` / `SUBSCRIBE_DONE`, `TRACK_STATUS`, track aliases, group timestamps, late-starting subgroups, and IETF datagrams over `track_subscriber` and `track_datagrams`, proven panic-free, total, and bounded.

## Plan

- Split additions into `<= 1,000`-LOC crates (`ietf_subscribe`, `ietf_datagrams`, plus targeted extensions in `ietf_tracks` and `moq_ietf_session`) on top of `ietf_setup`, `ietf_requests`, `track_subscriber`, and `track_datagrams`.
- Prove `#![never_panics]`, `#![total]`, bounded alias/subgroup/datagram tables, bounded waiting groups before track-name resolution, single stream termination, and `progress` contracts.
- Verify with two-endpoint `klaw` schedules (reordered subgroups, stream/buffer exhaustion, datagram drops) and bidirectional interop against `moq-net`'s IETF driver (debug, release, ASan, Miri).
- **Trust base:** Rattle proves 64-bit MIR only; `mir2rs` and interop tests are tested only. Run `just mir --upload` and `just ci`.

## Required

- [Retire `kodecs_h265` and `rbsp` shadow ports after `kodecs` graduation](/quest/m9/graduate/retire-kodecs-h265.md) - new feature expansion in `m11` is paused until the first two graduations retire (Decided 2026-12-27)

## Waiting

- moq-dev/moq: [Graduate moq_auth from rattle2 as native Rattle](https://github.com/moq-dev/moq/issues/13783) lands and `retire-moq-auth` retires the shadow port (new `m11` feature expansion paused until the first two graduations retire; Decided 2026-12-27). Check that `moq-dev/moq#13783` is closed and `rattle/moq_auth` is deleted.

## Related

- [Retire `moq_auth` shadow port after `moq` graduation](/quest/m14/retire-moq-auth.md) - second graduation gating `m11` feature expansion

## Hosts

- linux - proving the new Rattle crates and uploading MIR requires `x86_64` Linux
- x86_64
