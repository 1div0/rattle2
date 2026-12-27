# [M] Rename kixel-ai/rattle2 to kixel-ai/snek before release-snek-v0-2-0

## Goal

Rename the GitHub repository from `kixel-ai/rattle2` to `kixel-ai/snek` — together with `~/.cache/rattle2`, the `rattle/rattle2_moq_*` / `ffi` `rattle2-moq` crates, and `RATTLE2_*` native bench/FFI identifiers — after Wave 2 (`snek-drop-bwrap-sandbox.md` and `snek-multi-arch-proving.md`) lands and before publishing `snek-v0.2.0`, removing the `kixel-ai/rattle` vs `kixel-ai/rattle2` naming confusion cleanly in one pass so `snek-v0.2.0` and downstream unblocking in `moq-dev/kodecs` and `moq-dev/moq` start on `kixel-ai/snek` from day one.

Non-goals: changing the public `https://mir.moq.dev` object-store layout (already content-addressed by SHA-256), editing historical issue/PR/commit URLs or upstream license attribution in `.agents/skills/*/NOTICE`, or migrating unrelated downstream repositories before they adopt `snek-v0.2.0` (GitHub automatically redirects `kixel-ai/rattle2` -> `kixel-ai/snek`).

## Plan

Decided 2026-12-26 (maintainer, `/quest-plan`):
- ✅ Rename `kixel-ai/rattle2` -> `kixel-ai/snek` in a dedicated quest sequenced after Wave 2 lands and immediately before [`/quest/m19/release-snek-v0-2-0.md`](/quest/m19/release-snek-v0-2-0.md), so `snek-v0.2.0` ships under `kixel-ai/snek` with zero mid-flight disruption to in-flight Wave 2 PRs (rejected: renaming mid-flight while Wave 2 PRs run; skipping the rename).
- ✅ Rename `~/.cache/rattle2`, `rattle/rattle2_moq_*` / `ffi` `rattle2-moq`, and `RATTLE2_NATIVE_BENCH` / `native` identifiers in this same quest (accepting one-time cold caches and regenerated/re-proved MIR) rather than leaving stale `rattle2` names behind or splitting into a follow-up quest.

Implementation steps (after the maintainer completes the GitHub repo rename below):

- **Update repository identity across manifests, packaging, workflows, and tests:**
  - Update `repository = "kixel-ai/rattle2"` -> `repository = "kixel-ai/snek"` in [`snek.toml`](/snek.toml) (`mir.moq.dev` URLs stay content-addressed by SHA-256).
  - Update `kixel-ai/rattle2` URLs, guards, and repo strings across [`Cargo.toml`](/Cargo.toml), [`COPYRIGHT`](/COPYRIGHT), [`snek/package.nix`](/snek/package.nix), [`.github/workflows/armv7.yml`](/.github/workflows/armv7.yml#L47) (`if: github.repository == 'kixel-ai/rattle2'` — updating this guard so native ARMv7 CI keeps running after the rename!), [`.github/workflows/release.yml`](/.github/workflows/release.yml) (commented `gh attestation verify` examples; workflow `${{ github.repository }}` already updates automatically), [`snek/tests/standalone.sh`](/snek/tests/standalone.sh), [`snek/tests/consumer/build.rs`](/snek/tests/consumer/build.rs), [`snek/src/manifest/test.rs`](/snek/src/manifest/test.rs), [`snek/src/chains/test.rs`](/snek/src/chains/test.rs), and [`worker/tests/quiet.rs`](/worker/tests/quiet.rs).
  - Update active repo references in [`AGENTS.md`](/AGENTS.md), [`README.md`](/README.md), [`docs/proving.md`](/docs/proving.md) (lines 240–250, and other [`docs/`](/docs) files), [`rattle/PORTING.md`](/rattle/PORTING.md), [`.agents/skills/`](/.agents/skills) (`SKILL.md` / `references/`, keeping `NOTICE` historical attribution intact), and active `quest/` files (leaving historical issue/PR/commit links intact since GitHub redirects them, and running `just docs` if any catalog text changes).
- **Rename cache paths (`~/.cache/rattle2` -> `~/.cache/snek/rattle`):**
  - Move toolchain/checkout/root cache directories from `~/.cache/rattle2/{<commit>,roots,remote}` into `~/.cache/snek/rattle/{<commit>,roots,remote}` (keeping them separate from `~/.cache/snek/{mir,rs}` with no collision) across [`snek/src/repo.rs`](/snek/src/repo.rs), [`snek/src/toolchain.rs`](/snek/src/toolchain.rs), [`snek/src/sandbox.rs`](/snek/src/sandbox.rs), [`snek/src/main.rs`](/snek/src/main.rs), [`snek/src/tester.rs`](/snek/src/tester.rs) (and `snek/src/tester/*.rs`), [`snek/src/repo/test.rs`](/snek/src/repo/test.rs), [`snek/src/rs/inspect/test.rs`](/snek/src/rs/inspect/test.rs), [`snek/scale.py`](/snek/scale.py), [`snek/tests/artifacts.py`](/snek/tests/artifacts.py), [`rattle/sandbox.sh`](/rattle/sandbox.sh), [`rattle/test.sh`](/rattle/test.sh), [`rattle/test_runner.sh`](/rattle/test_runner.sh), [`rattle/test_external.sh`](/rattle/test_external.sh), [`rattle/on.sh`](/rattle/on.sh), [`flake.nix`](/flake.nix), and [`quest.toml`](/quest.toml).
- **Rename `rattle2_moq*` / `rattle2-moq` FFI crates and `RATTLE2_*` native identifiers:**
  - Rename `ffi/` crate `rattle2-moq` -> `snek-moq` (`ffi/Cargo.toml`, `ffi/api.json`, `ffi/library.toml`, `ffi/build.sh`, `ffi/test.*`, `ffi/measure.*`, `ffi/replay/`, `just/ffi.just`, `snek-ffi/libraries.sh`, `snek-ffi/python/*`) and regenerate/move `rattle/rattle2_moq_{c,py,pyraw}` -> `rattle/snek_moq_{c,py,pyraw}`.
  - Rename `RATTLE2_NATIVE_BENCH` -> `SNEK_NATIVE_BENCH` and remaining internal `rattle2` symbols across `rattle/native_bench.sh`, `rattle/native_bench/`, `native/`, `rattle/native_udp/`, `rattle/native_ffi/`, `rattle/fallible_collections/`, `stand-ins/tests/provider.rs`, and `generated/`.
  - Re-prove and upload refreshed MIR for every renamed/touched Rattle crate via `just mir --upload` so committed `mir/rpkg.sha256` and `mir/sources.sha256` match the new names cleanly.
- **Coordinate fleet & downstream follow-ups (issues only, no cross-repo edits here):**
  - Update or comment on [`kixel-ai/dotfiles#1750`](https://github.com/kixel-ai/dotfiles/issues/1750) (and file a `kixel-ai/dotfiles` follow-up if needed) so `fleet.toml`, `HOSTS.md`, and host checkouts/T3 projects across `azure-arm`, `azure-x64`, and `mini` point at `kixel-ai/snek`.
  - Comment on [`moq-dev/kodecs#679`](https://github.com/moq-dev/kodecs/issues/679) and [`moq-dev/moq#14480`](https://github.com/moq-dev/moq/issues/14480) noting that `snek-v0.2.0` publishes from `kixel-ai/snek`.
- **Verification (proven vs tested):**
  - **Proven:** 64-bit Rattle MIR of the renamed `snek_moq_{c,py,pyraw}` and any touched native/bench crates (checked by AnTT via `just mir --upload` and `just prove`).
  - **Tested only:** verify `git grep -i 'rattle2'` (covering hidden tracked files like `.github/workflows/*.yml`) leaves only intentional historical issue/PR/commit/NOTICE references, `quest check` and `quest fmt --ci` pass, `just test-standalone` passes against `kixel-ai/snek` with cold `~/.cache/snek`, and `nix develop --command quest gate just ci` passes.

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
