# [XS] Release snek-v0.3.0 with macOS proving and universal LLVM backend fallback

## Goal

Publish attested `snek-v0.3.0` archives from `main` via [`.github/workflows/release.yml`](/.github/workflows/release.yml) for `x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, and `x86_64-windows`, shipping native Apple Silicon macOS proving and automatic `mir2llvm` hosted executable execution on non-x86-64 hosts.

Non-goals: editing `.github/workflows/release.yml` (already completed), Windows proving, `x86_64-darwin` or `aarch64-windows` archives, or standalone non-`snek` releases on `kixel-ai/rattle` (tracked in [`kixel-ai/rattle#8`](https://github.com/kixel-ai/rattle/issues/8)).

## Plan

Steps after native macOS proving lands on `main`:

- Trigger `gh workflow run release.yml --ref main -f version=0.3.0` and wait for all four build jobs (`x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, `x86_64-windows`, each verified by `snek/tests/standalone.sh`) and the `publish` job to succeed.
- Verify `gh release view snek-v0.3.0` has all four platform archives + `SHA256SUMS` + passing `gh attestation verify`, and verify `snek toolchain` fetches the pre-compiled `aarch64-darwin` `stdlib` bundle cleanly from `https://mir.moq.dev`.
- Note what is proven vs tested: release archives and standalone smoke tests are tested only; Rattle MIR proofs were checked across Linux and macOS prior to merge.

## Waiting

- Maintainer (action): trigger `gh workflow run release.yml --ref main -f version=0.3.0` after native macOS proving lands on `main`, and verify `gh release view snek-v0.3.0` and `gh attestation verify` pass.

## Related

- [Fix macOS fuzzer gate break, fuzzer CI overhead, checked::OWN race, and stale docs](/quest/m9/fix-macos-fuzzer-gate-and-checked-race.md) - recommended to land before cutting `snek-v0.3.0` so the macOS binary ships without the `checked::OWN` race
- [Guard 32-bit mir2rs NonZero, native minsize i128 shifts, and Kotlin pack outputs](/quest/m9/fix-32bit-nonzero-minsize-i128-and-kotlin-pack.md) - recommended to land before cutting `snek-v0.3.0` so standalone `snek ffi pack --lang kotlin` ships clean
- [snek-v0.2.0 release](https://github.com/kixel-ai/rattle2/releases/tag/snek-v0.2.0) - shipped bwrap-free ARM64 Linux proving
- [`kixel-ai/rattle#8`](https://github.com/kixel-ai/rattle/issues/8) - low-priority standalone non-`snek` GitHub Releases on `kixel-ai/rattle`
