# [S] Take moq's verified late groups into the track engine's edge

## Goal

`just parity moq_track` agrees again on all eight scripts. A late group whose first frame is at its key counts toward both the live edge and expiry, as on moq's `main` ([moq#14229](https://github.com/moq-dev/moq/pull/14229)). The "Timed 7" join after an abort, from [PR 461](https://github.com/kixel-ai/rattle2/pull/461), still passes.

## Plan

- **Engine**: delete PR 461's block at the top of `Engine::edge` (`rattle/track_engine/src/find.rt`), so that `edge` (joins) and `front` (expiry) both read `came.newest` again. In `rattle/track_engine/src/late.rt` (the `starts` check), take a late group into `starts` but not into `bounds` when `it.came.is_bound(key) || time == key`. That is upstream's `Origin::Verified`. Note in a comment there that upstream skips this rule for tracks keyed by sequence. None of ours has timed frames: `moq_ietf_session` writes none.
- **Oracle**: the pin `net` (`1331ffec`) still treats such groups as `Unverified`. Backport only the `Origin::Verified` and `proven` lines of moq#14229 into `parity/net/patch.sh`, with a comment that names this quest. [moq-drift-and-cleanup.md](/quest/m9/moq-drift-and-cleanup.md) drops the backport at the pin bump.
- **Keep** `rattle/range_checks/src/audit.rt` as it is. "Timed 7" is valid under upstream's rule, because `write_at` takes no first frame that isn't at its key, and the auditor stays the second, independent check.
- **Regressions**: add the issue's `wanted` input `00000000e800c2815900f300c5c79c590000000055f7` and one `late` vector that the rule drives to the parity cases.
- **Prove** the six packages that use `track_engine` again once (`moq_track`, `moq_session`, `moq_ietf_session`, `moq_origin`, `sessions_c`, `native_relay/shard`), with `just mir --upload`. Then run `just parity moq_track` and `moq_session`'s range tests.
- A tried patch exists. With the block removed, `late.rt` changed and `patch.sh` backported, all eight scripts agreed on 200,000 inputs (6,250 of `ahead`), and all 40 range tests passed with `SCRIPTS=300000`. This is tested, not proven.
- Name PR 461 as the culprit with `quest pr caused-by`, at severity `low`.

## Waiting

- kixel-ai/rattle2#469: lands on `main` first (`gh pr view 469 --json state`), since it also edits `find.rt` and re-proves the same six packages

## Closes

- https://github.com/kixel-ai/rattle2/issues/518

## Related

- [moq-drift-and-cleanup.md](/quest/m9/moq-drift-and-cleanup.md) - drops the oracle backport and ports the rest of moq#14229 at the pin bump

## Hosts

- linux - Rattle only runs on x86-64 Linux
- x86_64
