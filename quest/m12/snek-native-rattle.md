# [S] Let the native runner decide by default

## Goal

On x86-64 Linux, `snek prove`, `check`, `status` and `explain` let [`snek_runner`](/README.md#the-runner-in-rattle) decide without `SNEK_RUNNER` being set, and unchanged runs are no slower than with the Rust.

## Plan

The runner works and is tested, and is off by default for two reasons.

- **Small unchanged runs are about 0.14 s slower,** as [measured](/README.md#the-runner-in-rattle). A full `prove` is as fast. Hashing Rattle's compiler, 112 MB, takes the runner 0.2 s on a thread of its own, and all else waits for it at the end.
  - The pinned Rattle's compiler already has `sha256_rounds` and `sha256_schedule` in MIR, just unexposed in `core`; [`kixel-ai/rattle#2`](https://github.com/kixel-ai/rattle/issues/2) and [`/quest/m19/sha-ni-and-mir-ops-lowering`](/quest/m19/sha-ni-and-mir-ops-lowering.md) expose and lower them (SHA-NI on x86-64, SHA2 on ARM64).
  - For `status` alone, which proves nothing, the runner may go by the file's size, times and inode, as the Rust does. Never for `prove`.
  - Don't hash in C: a wrong hash there could make a wrong `proven`, and its axiom would say all of SHA-256.
- **A host has no runner to begin with.** The Rust `snek` has to prove `snek_runner` first, and keep the program in `~/.cache/snek` by the hash of all that made it. Make it at setup, and fail loudly without it on x86-64 Linux, rather than letting the Rust decide in silence. Keep a way to ask for the Rust, which proves the runner itself.

Then drop what only the Rust needs to decide on x86-64 Linux, if other hosts don't use it.

## Related

- [The runner in Rattle](/README.md#the-runner-in-rattle) - what it does, trusts and is tested for
- [Lower `sha256_rounds`/`schedule` and newly exposed MIR ops](/quest/m19/sha-ni-and-mir-ops-lowering.md) - removes the 0.2 s SHA-256 hashing bottleneck
- [Enable native `aarch64-linux` proving in `snek` and Nix](/quest/m19/snek-multi-arch-proving.md) - extends proving and `snek_runner` to `aarch64-linux`

## Hosts

- linux - Rattle only runs on x86-64 Linux
- x86_64
