# [XS] Release snek-v0.3.0 with macOS proving and universal LLVM backend fallback

## Goal

Publish attested `snek-v0.3.0` archives from `main` via [`.github/workflows/release.yml`](/.github/workflows/release.yml) (whose release notes are updated by [`/quest/m19/macos-arm64-proving.md`](/quest/m19/macos-arm64-proving.md)) for `x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, and `x86_64-windows`, shipping native Apple Silicon macOS proving and automatic `mir2llvm` hosted executable execution on non-x86-64 hosts.

Non-goals: editing `.github/workflows/release.yml` (already completed in [`/quest/m19/macos-arm64-proving.md`](/quest/m19/macos-arm64-proving.md)), Windows proving, `x86_64-darwin` or `aarch64-windows` archives, or standalone non-`snek` releases on `kixel-ai/rattle` (tracked in [`kixel-ai/rattle#8`](https://github.com/kixel-ai/rattle/issues/8)).

## Plan

Steps once [`/quest/m19/macos-arm64-proving.md`](/quest/m19/macos-arm64-proving.md) and [`/quest/m19/snek-llvm-hosted-fallback.md`](/quest/m19/snek-llvm-hosted-fallback.md) land on `main`:

- Trigger `gh workflow run release.yml --ref main -f version=0.3.0` and wait for all four build jobs (`x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, `x86_64-windows`, each verified by `snek/tests/standalone.sh`) and the `publish` job to succeed.
- Verify `gh release view snek-v0.3.0` has all four platform archives + `SHA256SUMS` + passing `gh attestation verify`, and verify `snek toolchain` fetches the pre-compiled `aarch64-darwin` `stdlib` bundle cleanly from `https://mir.moq.dev`.
- Note what is proven vs tested: release archives and standalone smoke tests are tested only; Rattle MIR proofs were checked across Linux and macOS prior to merge.

## Waiting

- Maintainer (action): trigger `gh workflow run release.yml --ref main -f version=0.3.0` after [`/quest/m19/macos-arm64-proving.md`](/quest/m19/macos-arm64-proving.md) and [`/quest/m19/snek-llvm-hosted-fallback.md`](/quest/m19/snek-llvm-hosted-fallback.md) land on `main`, and verify `gh release view snek-v0.3.0` and `gh attestation verify` pass.

## Required

- [Enable native `aarch64-darwin` proving on macOS via `mir2llvm`](/quest/m19/macos-arm64-proving.md)
- [Use `mir2llvm` as universal non-x86-64 hosted executable backend in `snek`](/quest/m19/snek-llvm-hosted-fallback.md)

## Related

- [Release `snek-v0.2.0` with bwrap-free ARM64 Linux proving](/quest/m19/release-snek-v0-2-0.md)
- [`kixel-ai/rattle#8`](https://github.com/kixel-ai/rattle/issues/8) - low-priority standalone non-`snek` GitHub Releases on `kixel-ai/rattle`
