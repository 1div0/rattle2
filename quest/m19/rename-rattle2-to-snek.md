# [S] Rename kixel-ai/rattle2 to kixel-ai/snek before release-snek-v0-2-0

## Goal

Rename the GitHub repository from `kixel-ai/rattle2` to `kixel-ai/snek` after Wave 2 (`snek-drop-bwrap-sandbox.md` and `snek-multi-arch-proving.md`) lands and before publishing `snek-v0.2.0`, removing the `kixel-ai/rattle` vs `kixel-ai/rattle2` naming confusion so `snek-v0.2.0` and downstream unblocking in `moq-dev/kodecs` and `moq-dev/moq` start on `kixel-ai/snek` from day one.

Non-goals: changing the public `https://mir.moq.dev` object-store layout (already content-addressed by SHA-256), renaming `~/.cache/rattle2` cache directories (keep existing local caches warm), renaming internal Cargo/Python test crates (`rattle/rattle2_moq_*`, `RATTLE2_NATIVE_BENCH`), or migrating unrelated downstream repositories before they adopt `snek-v0.2.0` (GitHub automatically redirects `kixel-ai/rattle2` -> `kixel-ai/snek`).

## Plan

Decided 2026-12-26 (maintainer, `/quest-plan`):
- ✅ Rename `kixel-ai/rattle2` -> `kixel-ai/snek` in a dedicated `[S]` quest sequenced after Wave 2 lands and immediately before [`/quest/m19/release-snek-v0-2-0.md`](/quest/m19/release-snek-v0-2-0.md), so `snek-v0.2.0` ships under `kixel-ai/snek` with zero mid-flight disruption to in-flight Wave 2 PRs (rejected: renaming mid-flight while Wave 2 PRs run; skipping the rename).

Implementation steps (after the maintainer completes the GitHub repo rename below):

- **Update repository identity across manifests, packaging, workflows, and tests:**
  - Update `repository = "kixel-ai/rattle2"` -> `repository = "kixel-ai/snek"` in [`snek.toml`](/snek.toml) (does not change committed `mir/sources.sha256` or `mir.moq.dev` SHA-256 URLs).
  - Update `kixel-ai/rattle2` URLs, guards, and repo strings across [`Cargo.toml`](/Cargo.toml), [`snek/package.nix`](/snek/package.nix), [`.github/workflows/armv7.yml`](/.github/workflows/armv7.yml#L47) (`if: github.repository == 'kixel-ai/rattle2'` — updating this guard so native ARMv7 CI keeps running after the rename!), [`.github/workflows/release.yml`](/.github/workflows/release.yml) (commented `gh attestation verify` examples; workflow `${{ github.repository }}` already updates automatically), [`snek/tests/standalone.sh`](/snek/tests/standalone.sh), [`snek/tests/consumer/build.rs`](/snek/tests/consumer/build.rs), [`snek/src/manifest/test.rs`](/snek/src/manifest/test.rs), [`snek/src/chains/test.rs`](/snek/src/chains/test.rs), and [`worker/tests/quiet.rs`](/worker/tests/quiet.rs).
  - Update active repo references in [`AGENTS.md`](/AGENTS.md), [`README.md`](/README.md), [`docs/proving.md`](/docs/proving.md) (lines 240–250, and other [`docs/`](/docs) files), [`rattle/PORTING.md`](/rattle/PORTING.md), and active `quest/` files (leaving historical issue/PR/commit links intact since GitHub redirects them, and running `just docs` if any catalog text changes).
- **Coordinate fleet & downstream follow-ups (issues only, no cross-repo edits here):**
  - Update or comment on [`kixel-ai/dotfiles#1750`](https://github.com/kixel-ai/dotfiles/issues/1750) (and file a `kixel-ai/dotfiles` follow-up if needed) so `fleet.toml`, `HOSTS.md`, and host checkouts/T3 projects across `azure-arm`, `azure-x64`, and `mini` point at `kixel-ai/snek`.
  - Comment on [`moq-dev/kodecs#679`](https://github.com/moq-dev/kodecs/issues/679) and [`moq-dev/moq#14480`](https://github.com/moq-dev/moq/issues/14480) noting that `snek-v0.2.0` publishes from `kixel-ai/snek`.
- **Verification (proven vs tested):**
  - **Proven:** nothing new (no Rattle crate sources or proofs change).
  - **Tested only:** verify `git grep 'kixel-ai/rattle2'` (covering hidden tracked files like `.github/workflows/*.yml`) leaves only intentional historical issue/PR/commit references, `quest check` and `quest fmt --ci` pass, `just test-standalone` passes against `kixel-ai/snek`, and `nix develop --command quest gate just ci` passes.

## Waiting

- Maintainer (action): once [`/quest/m9/snek-drop-bwrap-sandbox.md`](/quest/m9/snek-drop-bwrap-sandbox.md) and [`/quest/m19/snek-multi-arch-proving.md`](/quest/m19/snek-multi-arch-proving.md) land (with no conflicting `/quest-yolo` workers mid-flight), rename the GitHub repository via `gh repo rename snek -R kixel-ai/rattle2` (or GitHub Settings) and confirm host remotes/checkouts are ready.

## Required

- [Drop `bwrap` sandboxing and Nix `rattle-root` from `snek` in favor of staged per-step temp directories](/quest/m9/snek-drop-bwrap-sandbox.md)
- [Enable native `aarch64-linux` proving and `mir --upload` in `snek`](/quest/m19/snek-multi-arch-proving.md)

## Related

- [Release `snek-v0.2.0` with bwrap-free ARM64 Linux proving](/quest/m19/release-snek-v0-2-0.md) - ships right after this rename so `snek-v0.2.0` publishes under `kixel-ai/snek`
- [`kixel-ai/dotfiles#1750`](https://github.com/kixel-ai/dotfiles/issues/1750) - fleet placement and host checkout naming
- [`moq-dev/kodecs#679`](https://github.com/moq-dev/kodecs/issues/679) - downstream ARM64 unblocking on `snek-v0.2.0`
- [`moq-dev/moq#14480`](https://github.com/moq-dev/moq/issues/14480) - downstream ARM64 unblocking on `snek-v0.2.0`
