# [XS] Release snek-v0.1.1 with bwrap-free staged-tempdir sandbox

## Goal

Publish `snek-v0.1.1` from `main` via [`.github/workflows/release.yml`](/.github/workflows/release.yml) after [`/quest/m9/snek-drop-bwrap-sandbox.md`](/quest/m9/snek-drop-bwrap-sandbox.md) lands (unless superseded directly by [`/quest/m19/release-snek-v0-2-0.md`](/quest/m19/release-snek-v0-2-0.md) if `aarch64-linux` proving lands first), with attested archives for `x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, and `x86_64-windows` passing `snek/tests/standalone.sh`, so downstream repositories such as `moq-dev/kodecs#642` can prove inside `systemd-nspawn` and hardened Linux CI runners without `bwrap` or Nix `rattle-root`.

Non-goals: bumping `moq-dev/kodecs#642` or re-running its CI workflows (belongs in `moq-dev/kodecs`).

## Plan

- Wait for [`/quest/m9/snek-drop-bwrap-sandbox.md`](/quest/m9/snek-drop-bwrap-sandbox.md) to land on `main`.
- Trigger `gh workflow run release.yml --ref main -f version=0.1.1` and wait for all four build jobs (`x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, `x86_64-windows`, each verified by `snek/tests/standalone.sh`) and the `publish` job (which writes `SHA256SUMS`, signs build provenance attestations, and creates tag + release `snek-v0.1.1`) to succeed.
- Verify `gh release view snek-v0.1.1` lists all four `snek-<platform>.tar.gz` archives and `SHA256SUMS`, and verify build provenance with `gh attestation verify`.
- Note what is only tested: the release workflow builds and tests standalone extraction and translation, while proof verification was already run on `x86_64-linux` before merge.

## Waiting

- Maintainer (action): trigger `gh workflow run release.yml --ref main -f version=0.1.1` after [`/quest/m9/snek-drop-bwrap-sandbox.md`](/quest/m9/snek-drop-bwrap-sandbox.md) lands on `main` **only if `snek-v0.2.0` has not already been published** (otherwise skip and delete this quest so `--latest` never regresses to `0.1.1`), and verify `gh release view snek-v0.1.1` has all four platform archives, `SHA256SUMS`, and build provenance attestations.

## Required

- [Drop `bwrap` sandboxing and Nix `rattle-root` in favor of staged per-step temp directories](/quest/m9/snek-drop-bwrap-sandbox.md) - removes `bwrap` and container `/proc` failures to ship in `snek-v0.1.1`

## Related

- [`kixel-ai/rattle2#507`](https://github.com/kixel-ai/rattle2/issues/507) - upstream tracking issue fixed by `/quest/m9/snek-drop-bwrap-sandbox.md`
- [Release `snek-v0.2.0` with bwrap-free ARM64 Linux proving](/quest/m19/release-snek-v0-2-0.md) - supersedes `v0.1.1` if `aarch64-linux` proving lands concurrently
- [`moq-dev/kodecs#642`](https://github.com/moq-dev/kodecs/pull/642) - downstream Vertical Slice #1 PR to retest against `snek-v0.1.1` on `azure-x64` and `desktop` runners
- [`kixel-ai/dotfiles#1776`](https://github.com/kixel-ai/dotfiles/issues/1776) - self-hosted runner tracking issue
