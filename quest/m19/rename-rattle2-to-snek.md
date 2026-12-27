# [M] Rename kixel-ai/rattle2 to kixel-ai/snek after release-snek-v0-2-0 and first graduations

## Goal

Rename the GitHub repository from `kixel-ai/rattle2` to `kixel-ai/snek` — together with `~/.cache/rattle2` (`~/.cache/snek/rattle`), `~/.cache/rattle2-ci` (`~/.cache/snek/tests`), the `rattle/rattle2_moq_*` / `ffi` `rattle2-moq` crates (`snek-moq` / `snek_moq_*`), and `RATTLE2_*` environment/native identifiers — after [`/quest/m19/release-snek-v0-2-0.md`](/quest/m19/release-snek-v0-2-0.md) ships and the first downstream graduations ([`/quest/m9/graduate/retire-kodecs-h265.md`](/quest/m9/graduate/retire-kodecs-h265.md) and [`/quest/m14/retire-moq-auth.md`](/quest/m14/retire-moq-auth.md)) retire their shadow ports, removing the `kixel-ai/rattle` vs `kixel-ai/rattle2` naming confusion without blocking `snek-v0.2.0` or `azure-arm` unblocking in `moq-dev/kodecs` and `moq-dev/moq`.

Non-goals: changing the public `https://mir.moq.dev` object-store layout (already content-addressed by SHA-256), editing historical issue/PR/commit URLs or upstream Apache-2.0 attribution notices (`.agents/skills/*/NOTICE`), or migrating unrelated downstream repositories before they adopt the next `snek` release (GitHub automatically redirects `kixel-ai/rattle2` -> `kixel-ai/snek`).

## Plan

Decided 2026-12-27 (maintainer, `/quest-plan`, superseding the 2026-12-26 pre-`v0.2.0` sequencing pick):
- ✅ Defer `kixel-ai/rattle2` -> `kixel-ai/snek` until after [`/quest/m19/release-snek-v0-2-0.md`](/quest/m19/release-snek-v0-2-0.md) and the first two shadow-port graduations ([`/quest/m9/graduate/retire-kodecs-h265.md`](/quest/m9/graduate/retire-kodecs-h265.md) and [`/quest/m14/retire-moq-auth.md`](/quest/m14/retire-moq-auth.md)) land, so `snek-v0.2.0` unblocks `azure-arm` immediately without a multi-host rename bottleneck (rejected: keeping the rename directly in front of `snek-v0.2.0`).
- ✅ Keep renaming `~/.cache/rattle2` (`~/.cache/snek/rattle`, updating test scripts to link `snek/rattle` separately from the rest of `snek`), `~/.cache/rattle2-ci` (`~/.cache/snek/tests`), `rattle/rattle2_moq_*` / `ffi` `rattle2-moq` (`snek-moq` / `snek_moq_*`), and `RATTLE2_*` identifiers together in this quest once it runs.

Implementation steps (after the maintainer completes the GitHub repo rename below):

- **Update repository identity across manifests, packaging, workflows, and tests:**
  - Update `repository = "kixel-ai/rattle2"` -> `repository = "kixel-ai/snek"` in [`snek.toml`](/snek.toml) (`mir.moq.dev` URLs stay content-addressed by SHA-256).
  - Update `kixel-ai/rattle2` URLs, guards, descriptions, and repo strings across [`Cargo.toml`](/Cargo.toml), [`COPYRIGHT`](/COPYRIGHT), [`flake.nix`](/flake.nix), [`snek/package.nix`](/snek/package.nix), [`.github/workflows/armv7.yml`](/.github/workflows/armv7.yml#L47) (`if: github.repository == 'kixel-ai/rattle2'` — updating this guard so native ARMv7 CI keeps running after the rename!), [`.github/workflows/release.yml`](/.github/workflows/release.yml) (commented `gh attestation verify` examples; workflow `${{ github.repository }}` already updates automatically), [`snek/tests/standalone.sh`](/snek/tests/standalone.sh), [`snek/tests/consumer/build.rs`](/snek/tests/consumer/build.rs), [`snek/src/manifest/test.rs`](/snek/src/manifest/test.rs), and [`snek/src/rs/inspect/test.rs`](/snek/src/rs/inspect/test.rs).
  - Update active repo references in [`AGENTS.md`](/AGENTS.md), [`README.md`](/README.md), [`docs/proving.md`](/docs/proving.md) (lines 240–250, and other [`docs/`](/docs) files including [`docs/testing.md`](/docs/testing.md)), [`rattle/PORTING.md`](/rattle/PORTING.md), [`.agents/skills/`](/.agents/skills) (`SKILL.md` / `references/`, keeping `NOTICE` historical attribution intact), and active `quest/` files (leaving historical issue/PR/commit links intact since GitHub redirects them, and running `just docs` if any catalog text changes).
- **Rename cache paths (`~/.cache/rattle2` -> `~/.cache/snek/rattle`, `~/.cache/rattle2-ci` -> `~/.cache/snek/tests`):**
  - Move toolchain/checkout/root cache directories from `~/.cache/rattle2/{<commit>,roots,remote}` into `~/.cache/snek/rattle/{<commit>,roots,remote}` and move the test-pass cache `~/.cache/rattle2-ci` (`snek/src/tester.rs:94`) into `~/.cache/snek/tests` across [`snek/src/repo.rs`](/snek/src/repo.rs), [`snek/src/toolchain.rs`](/snek/src/toolchain.rs), [`snek/src/sandbox.rs`](/snek/src/sandbox.rs), [`snek/src/tester.rs`](/snek/src/tester.rs) (and `snek/src/tester/passes.rs`), [`snek/src/repo/test.rs`](/snek/src/repo/test.rs), [`snek/tests/artifacts.py`](/snek/tests/artifacts.py), [`rattle/sandbox.sh`](/rattle/sandbox.sh), and [`rattle/on.sh`](/rattle/on.sh).
  - Update test/scale scripts that reset `~/.cache/snek` while reusing the host toolchain cache ([`rattle/test.sh`](/rattle/test.sh), [`rattle/test_external.sh`](/rattle/test_external.sh), [`rattle/test_runner.sh`](/rattle/test_runner.sh), [`snek/scale.py`](/snek/scale.py)) to symlink `snek/rattle` separately from the fresh per-test `snek` directory so private test writes never mutate the shared host toolchain cache.
- **Rename `rattle2_moq*` / `rattle2-moq` FFI crates and `RATTLE2_*` env/native identifiers:**
  - Rename `ffi/` crate `rattle2-moq` -> `snek-moq` (`ffi/Cargo.toml`, `ffi/api.json`, `ffi/library.toml`, `ffi/build.sh`, `ffi/test.*`, `ffi/measure.*`, `ffi/replay/`, `just/ffi.just`, `quest.toml` `rattle2_moq_*` globs, `snek-ffi/libraries.sh`, `snek-ffi/python/*`) and regenerate/move `rattle/rattle2_moq_{c,py,pyraw}` -> `rattle/snek_moq_{c,py,pyraw}`.
  - Rename environment variables (`RATTLE2_NO_CACHE` -> `SNEK_NO_CACHE`, `RATTLE2_EMULATOR` -> `SNEK_EMULATOR`, `RATTLE2_ENDS` -> `SNEK_ENDS`, `RATTLE2_NATIVE_BENCH` -> `SNEK_NATIVE_BENCH`) consistently across [`justfile`](/justfile), [`snek/src/main.rs`](/snek/src/main.rs), `snek/src/tester/{cli,attempt,passes}.rs`, [`generated/boundary/tests/panic.rs`](/generated/boundary/tests/panic.rs), [`stand-ins/tests/provider.rs`](/stand-ins/tests/provider.rs), and [`docs/testing.md`](/docs/testing.md).
  - Rename remaining internal `rattle2_*` native/bench symbols (`rattle2_bench_*`, `rattle2_call_*`, `rattle2_udp_*`) across `rattle/native_bench.sh`, `rattle/native_bench/`, `native/`, `rattle/native_udp/`, `rattle/native_ffi/`, and `generated/`.
  - Re-prove and upload refreshed MIR for every renamed/touched proven Rattle crate (`snek_moq_{c,py,pyraw}`, `native_udp`, `native_ffi`) via `just mir --upload` so committed `mir/rpkg.sha256` and `mir/sources.sha256` match cleanly.
- **Coordinate fleet & downstream follow-ups (issues only, no cross-repo edits here):**
  - Update or comment on [`kixel-ai/dotfiles#1750`](https://github.com/kixel-ai/dotfiles/issues/1750) (and file a `kixel-ai/dotfiles` follow-up if needed) so `fleet.toml`, `HOSTS.md`, and host checkouts/T3 projects across `azure-arm`, `azure-x64`, and `mini` point at `kixel-ai/snek`.
  - Comment on [`moq-dev/kodecs#679`](https://github.com/moq-dev/kodecs/issues/679) and [`moq-dev/moq#14480`](https://github.com/moq-dev/moq/issues/14480) noting that `snek-v0.2.0` was published from `kixel-ai/rattle2` (which GitHub redirects) and that subsequent `snek` releases publish from `kixel-ai/snek`.
- **Verification (proven vs tested):**
  - **Proven:** 64-bit Rattle MIR of the renamed `snek_moq_{c,py,pyraw}`, `native_udp`, and `native_ffi` (the last conditional on its 48 foreign axioms), checked by AnTT via `just mir --upload` and `just prove`. (`rattle/native_bench` is compiled `--unproved` and is tested only.)
  - **Tested only:** verify `git grep -i 'rattle2'` (covering hidden tracked files like `.github/workflows/*.yml`) leaves only intentional historical issue/PR/commit URLs and Apache-2.0 attribution notices (`NOTICE`, `Changed by rattle2:`), `quest check` and `quest fmt --ci` pass, `just test-standalone` passes against `kixel-ai/snek` with cold `~/.cache/snek/rattle`, `just native-ffi-bench sim` passes for the renamed `native_bench` symbols, and `nix develop --command quest gate just ci` passes.

## Waiting

- Maintainer (action): once [`/quest/m19/release-snek-v0-2-0.md`](/quest/m19/release-snek-v0-2-0.md), [`/quest/m9/graduate/retire-kodecs-h265.md`](/quest/m9/graduate/retire-kodecs-h265.md), and [`/quest/m14/retire-moq-auth.md`](/quest/m14/retire-moq-auth.md) land (with no conflicting `/quest-yolo` workers mid-flight), rename the GitHub repository via `gh repo rename snek -R kixel-ai/rattle2` (or GitHub Settings) and confirm host remotes/checkouts are ready.

## Required

- [Release `snek-v0.2.0` with bwrap-free ARM64 Linux proving](/quest/m19/release-snek-v0-2-0.md)
- [Retire `kodecs_h265` and `rbsp` shadow ports after `kodecs` graduation](/quest/m9/graduate/retire-kodecs-h265.md)
- [Retire `moq_auth` shadow port after `moq` graduation](/quest/m14/retire-moq-auth.md)

## Related

- [`kixel-ai/dotfiles#1750`](https://github.com/kixel-ai/dotfiles/issues/1750) - fleet placement and host checkout naming
- [`moq-dev/kodecs#679`](https://github.com/moq-dev/kodecs/issues/679) - downstream ARM64 unblocking on `snek-v0.2.0`
- [`moq-dev/moq#14480`](https://github.com/moq-dev/moq/issues/14480) - downstream ARM64 unblocking on `snek-v0.2.0`

## Hosts

- linux
- x86_64 - proves and runs renamed `native_udp`, `native_ffi`, and `just native-ffi-bench sim`
