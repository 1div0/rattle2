# [XS] Release snek-v0.2.0 with bwrap-free ARM64 Linux proving

## Goal

Publish attested `snek-v0.2.0` archives from `main` via [`.github/workflows/release.yml`](/.github/workflows/release.yml) (whose release notes are updated by [`/quest/m19/snek-multi-arch-proving.md`](/quest/m19/snek-multi-arch-proving.md)) for `x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, and `x86_64-windows`, immediately unblocking downstream Rattle rewrites on `azure-arm` in [`moq-dev/kodecs#679`](https://github.com/moq-dev/kodecs/issues/679) and [`moq-dev/moq#14480`](https://github.com/moq-dev/moq/issues/14480) in parallel, and retiring [`/quest/m9/release-snek-v0-1-1.md`](/quest/m9/release-snek-v0-1-1.md) if `v0.1.1` has not shipped yet.

Non-goals: editing `.github/workflows/release.yml` (already completed in [`/quest/m19/snek-multi-arch-proving.md`](/quest/m19/snek-multi-arch-proving.md)), expanding the release matrix to `x86_64-darwin` or `aarch64-windows`, macOS proving (ships in [`/quest/m19/release-snek-v0-3-0.md`](/quest/m19/release-snek-v0-3-0.md)), or publishing standalone non-`snek` releases on `kixel-ai/rattle` (tracked in [`kixel-ai/rattle#8`](https://github.com/kixel-ai/rattle/issues/8)).

## Plan

Decided 2026-12-26 (maintainer, `/quest-plan`):
- ✅ Keep the existing 4-target `snek` release matrix (`x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, `x86_64-windows`) and cut `snek-v0.2.0` once bwrap-free + `aarch64-linux` proving lands (rejected: adding `x86_64-darwin` or `aarch64-windows`).
- ✅ Unblock `moq-dev/moq` Rattle setup ([`moq-dev/moq#14480`](https://github.com/moq-dev/moq/issues/14480)) in parallel with `moq-dev/kodecs#642` / [`#679`](https://github.com/moq-dev/kodecs/issues/679) as soon as `snek-v0.2.0` ships (rejected: keeping `moq` waiting sequentially on `kodecs#539`).

Decided 2026-12-27 (maintainer, `/quest-plan`):
- ✅ Gate `snek-v0.2.0` on [`/quest/m9/snek-staged-runner-hardening.md`](/quest/m9/snek-staged-runner-hardening.md) and defer [`/quest/m19/rename-rattle2-to-snek.md`](/quest/m19/rename-rattle2-to-snek.md) until after `snek-v0.2.0` and the first shadow-port graduations (`retire-kodecs-h265` + `retire-moq-auth`), so `azure-arm` proving unblocks `moq-dev/kodecs` and `moq-dev/moq` without a rename bottleneck (rejected: keeping the repo rename in front of `v0.2.0`).

Steps once [`/quest/m9/snek-staged-runner-hardening.md`](/quest/m9/snek-staged-runner-hardening.md) and [`/quest/m19/snek-multi-arch-proving.md`](/quest/m19/snek-multi-arch-proving.md) are merged on `main`:

- Trigger `gh workflow run release.yml --ref main -f version=0.2.0` and wait for all four build jobs (`x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, `x86_64-windows`, each verified by `snek/tests/standalone.sh`) and the `publish` job to succeed.
- Verify `gh release view snek-v0.2.0` lists all four `snek-<platform>.tar.gz` archives + `SHA256SUMS`, verify `gh attestation verify` passes, and verify the pre-compiled `aarch64-linux` and `x86_64-linux` `stdlib-<sha>.tar.zst` bundles fetch cleanly from `https://mir.moq.dev`.
- If [`/quest/m9/release-snek-v0-1-1.md`](/quest/m9/release-snek-v0-1-1.md) is still present on `main`, delete it in this quest's completion PR so `v0.1.1` is never published with `--latest` after `v0.2.0`.
- Note what is proven vs tested: `snek-v0.2.0` packaging, standalone checks, and `mir.moq.dev` downloads are tested only; Rattle MIR proofs were checked on `x86_64-linux` and `aarch64-linux` prior to merge.

## Waiting

- Maintainer (action): trigger `gh workflow run release.yml --ref main -f version=0.2.0` after [`/quest/m9/snek-staged-runner-hardening.md`](/quest/m9/snek-staged-runner-hardening.md) and [`/quest/m19/snek-multi-arch-proving.md`](/quest/m19/snek-multi-arch-proving.md) land on `main`, and verify `gh release view snek-v0.2.0` and `gh attestation verify` pass.

## Required

- [Harden snek staged runner, snek_runner trust boundary, process teardown, and release gates](/quest/m9/snek-staged-runner-hardening.md)
- [Enable native `aarch64-linux` proving and `mir --upload` in `snek`](/quest/m19/snek-multi-arch-proving.md)

## Related

- [Rename `kixel-ai/rattle2` to `kixel-ai/snek` after `release-snek-v0-2-0` and first graduations](/quest/m19/rename-rattle2-to-snek.md) - deferred past `v0.2.0` so `azure-arm` unblocks immediately

- [`moq-dev/kodecs#679`](https://github.com/moq-dev/kodecs/issues/679) - unblocks `kodecs#642` and all `kodecs` Rattle rewrites on `azure-arm` once `snek-v0.2.0` ships
- [`moq-dev/moq#14480`](https://github.com/moq-dev/moq/issues/14480) - unblocks `moq-auth-rattle` and Wave 1 `moq` graduations on `azure-arm` in parallel once `snek-v0.2.0` ships
- [`kixel-ai/dotfiles#1750`](https://github.com/kixel-ai/dotfiles/issues/1750) - places `kixel-ai/rattle2` primarily on `azure-arm`
- [Release `snek-v0.1.1` with bwrap-free staged-tempdir runner](/quest/m9/release-snek-v0-1-1.md) - deleted by this quest if still open when `v0.2.0` ships
- [Release `snek-v0.3.0` with macOS proving and universal LLVM backend fallback](/quest/m19/release-snek-v0-3-0.md)
