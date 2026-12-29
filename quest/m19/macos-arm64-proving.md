# [M] Check byte-identical self-hosting on ARM64 macOS

## Goal

Determine why the native compiler export and bootstrap on Apple Silicon give different bytes from the pinned Darwin build. Establish a reproducible comparison of hosted packages and compiler binaries. This is a test of the toolchain, separate from Rattle's proofs about program MIR.

## Plan

- The [maintainer deferred exact self-hosting parity](https://github.com/kixel-ai/snek/pull/587#issuecomment-8189916853) from native proving. On `mini`, [the exporter](/rattle/packages.sh) and [the bootstrap](/rattle/bootstrap-arm64.sh) completed, but the hosted package hashes differed and the rebuilt compiler's SHA-256 started with `80a60f9a` while the pinned compiler's started with `33302ba6`.
- Compare exports from the same Rattle commit using the pinned compiler on each host. Check the first differing inputs, including generated sources, shims and paths. Compare the resulting MIR before linking, then compare stripped Mach-O executables, UUIDs and signatures.
- Record the exact inputs and hashes for a repeatable self-hosting test. A passing `snek prove --check` compares the repository's program outputs and cannot establish compiler reproducibility.

## Hosts

- macos - run the native export and bootstrap on Apple Silicon
- aarch64
- linux - compare the reference export
