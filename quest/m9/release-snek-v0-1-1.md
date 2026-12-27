# [XS] Release snek-v0.1.1 with container-safe sandbox

## Goal

Publish `snek-v0.1.1` from `main` via [`.github/workflows/release.yml`](/.github/workflows/release.yml) after [`/quest/m9/snek-container-proc.md`](/quest/m9/snek-container-proc.md) lands, with attested archives for `x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, and `x86_64-windows` passing `snek/tests/standalone.sh`, so downstream repositories such as `moq-dev/kodecs#642` can prove inside `systemd-nspawn` and hardened Linux CI runners.

Non-goals: bumping `moq-dev/kodecs#642` or re-running its CI workflows (belongs in `moq-dev/kodecs`).

## Plan

- Wait for [`/quest/m9/snek-container-proc.md`](/quest/m9/snek-container-proc.md) to land on `main`.
- Trigger `gh workflow run release.yml --ref main -f version=0.1.1` and wait for all four build jobs (`x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, `x86_64-windows`, each verified by `snek/tests/standalone.sh`) and the `publish` job (which writes `SHA256SUMS`, signs build provenance attestations, and creates tag + release `snek-v0.1.1`) to succeed.
- Verify `gh release view snek-v0.1.1` lists all four `snek-<platform>.tar.gz` archives and `SHA256SUMS`, and verify build provenance with `gh attestation verify`.
- Note what is only tested: the release workflow builds and tests standalone extraction and translation, while proof verification was already run on `x86_64-linux` before merge.

## Waiting

- Maintainer (action): trigger `gh workflow run release.yml --ref main -f version=0.1.1` after [`/quest/m9/snek-container-proc.md`](/quest/m9/snek-container-proc.md) lands on `main`, and verify `gh release view snek-v0.1.1` has all four platform archives, `SHA256SUMS`, and build provenance attestations.

## Required

- [Run snek, snek_runner, and sandbox.sh without mounting procfs inside Linux containers](/quest/m9/snek-container-proc.md) - contains the container-safe sandbox fix to ship in `snek-v0.1.1`

## Related

- [`kixel-ai/rattle2#507`](https://github.com/kixel-ai/rattle2/issues/507) - upstream tracking issue fixed by `/quest/m9/snek-container-proc.md`
- [`moq-dev/kodecs#642`](https://github.com/moq-dev/kodecs/pull/642) - downstream Vertical Slice #1 PR to retest against `snek-v0.1.1` on `azure-x64` and `desktop` runners
- [`kixel-ai/dotfiles#1776`](https://github.com/kixel-ai/dotfiles/issues/1776) - self-hosted runner tracking issue
