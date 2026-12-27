# [M] Prove bounded re-asks and no stranded readers for followed tracks

## Goal

Prove the two properties deferred from followed-track subscriptions per the maintainer decision on [PR #269](https://github.com/kixel-ai/rattle2/pull/269): no group is asked for twice by one subscription except within a range whose ends are missing (and no group is given to a reader twice), and no reader waiting for a group is forgotten.

## Plan

- **No redundant re-asks or duplicate delivery:** Keep the settled `never split` trimming and gap-joining design of [`session_wants`](/rattle/session_wants). Extend `session_wants` / `session_feed` contracts beyond single-range `Trims` to prove that across range handovers and updates within one subscription, each newly requested range starts and ends with an unaccounted-for group (so no already-accounted group is asked for again except inside a range whose ends are missing), and no group is delivered to a reader twice.
- **No stranded waiting readers:** Tie `track_engine`'s linear `Owed` to the state of every waiting reader across `session_feed` and `moq_session`, proving that every reader waiting for a group is settled once no subscription owes it or the track ends.
- **Docs:** Update the proven-vs-tested table (`README.md` or the split per-crate doc) to move both properties from tested to proven.

## Required

- [ranges-asked-feed.md](/quest/m11/moq-lite-session/ranges-asked-feed.md) - followed tracks must land before strengthening their proofs
- [Retire `kodecs_h265` and `rbsp` shadow ports after `kodecs` graduation](/quest/m9/graduate/retire-kodecs-h265.md) - new feature/proof expansion in `m11` is paused until the first two graduations retire (Decided 2026-12-27)

## Waiting

- moq-dev/moq: [Graduate moq_auth from rattle2 as native Rattle](https://github.com/moq-dev/moq/issues/13783) lands and `retire-moq-auth` retires the shadow port (new `m11` feature/proof expansion paused until the first two graduations retire; Decided 2026-12-27). Check that `moq-dev/moq#13783` is closed and `rattle/moq_auth` is deleted.

## Related

- [Retire `moq_auth` shadow port after `moq` graduation](/quest/m14/retire-moq-auth.md) - second graduation gating `m11` expansion

## Hosts

- linux - Rattle only runs on x86-64 Linux
- x86_64
