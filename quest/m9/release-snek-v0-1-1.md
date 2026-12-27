# [XS] Release snek-v0.1.1 with bwrap-free staged-tempdir sandbox

## Goal

Publish `snek-v0.1.1` from `main` via [`.github/workflows/release.yml`](/.github/workflows/release.yml) after the bwrap-free staged runner lands (unless superseded directly by [`/quest/m19/release-snek-v0-2-0.md`](/quest/m19/release-snek-v0-2-0.md) if `aarch64-linux` proving lands first), with attested archives for `x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, and `x86_64-windows` passing `snek/tests/standalone.sh`, so downstream repositories such as `moq-dev/kodecs#642` can prove inside `systemd-nspawn` and hardened Linux CI runners without `bwrap` or Nix `rattle-root`.

Non-goals: bumping `moq-dev/kodecs#642` or re-running its CI workflows (belongs in `moq-dev/kodecs`).

## Plan

Decided 2026-12-27 (maintainer, `/quest-plan`):
- ✅ Gate `snek-v0.1.1` (and `snek-v0.2.0`) on [`/quest/m9/snek-staged-runner-hardening.md`](/quest/m9/snek-staged-runner-hardening.md) so the `#525`/`#470` trust-boundary, process-teardown, Windows, and `release.yml` regressions are fixed before publishing (rejected: cutting `v0.1.1` directly from `#525`; deleting `v0.1.1` outright).

- Wait for [`/quest/m9/snek-staged-runner-hardening.md`](/quest/m9/snek-staged-runner-hardening.md) to land on `main`.
- Trigger `gh workflow run release.yml --ref main -f version=0.1.1` and wait for all four build jobs (`x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, `x86_64-windows`, each verified by `snek/tests/standalone.sh`) and the `publish` job (which writes `SHA256SUMS`, signs build provenance attestations, and creates tag + release `snek-v0.1.1`) to succeed.
- Verify `gh release view snek-v0.1.1` lists all four `snek-<platform>.tar.gz` archives and `SHA256SUMS`, and verify build provenance with `gh attestation verify`.
- Note what is only tested: the release workflow builds and tests standalone extraction and translation, while proof verification was already run on `x86_64-linux` before merge.

## Required

- [Harden snek staged runner, snek_runner trust boundary, process teardown, and release gates](/quest/m9/snek-staged-runner-hardening.md)

## Waiting

- Maintainer (action): trigger `gh workflow run release.yml --ref main -f version=0.1.1` after [`/quest/m9/snek-staged-runner-hardening.md`](/quest/m9/snek-staged-runner-hardening.md) lands on `main` **only if `snek-v0.2.0` has not already been published** (otherwise skip and delete this quest so `--latest` never regresses to `0.1.1`), and verify `gh release view snek-v0.1.1` has all four platform archives, `SHA256SUMS`, and build provenance attestations.

## Related

- [`kixel-ai/rattle2#507`](https://github.com/kixel-ai/rattle2/issues/507) - upstream tracking issue fixed by the bwrap-free staged runner
- [Release `snek-v0.2.0` with bwrap-free ARM64 Linux proving](/quest/m19/release-snek-v0-2-0.md) - supersedes `v0.1.1` if `aarch64-linux` proving lands concurrently
- [`moq-dev/kodecs#642`](https://github.com/moq-dev/kodecs/pull/642) - downstream Vertical Slice #1 PR to retest against `snek-v0.1.1` on `azure-x64` and `desktop` runners
- [`kixel-ai/dotfiles#1776`](https://github.com/kixel-ai/dotfiles/issues/1776) - self-hosted runner tracking issue
