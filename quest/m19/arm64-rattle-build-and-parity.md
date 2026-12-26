# [M] Build native aarch64-linux rattle, mirtext, interpret, and lines via mir2llvm and verify MIR parity

## Goal

Build native `aarch64-linux` executables for full `compiler/cli/rattle` (all 209 crates linked against native Cargo-built `antt-facade` + `antt.shims`), `mirtext`, `interpret`, `join`, `random_program`, and `rattle/lines` via `mir2llvm`, produce the `aarch64-linux` `stdlib-<sha>.tar.zst` bundle on `azure-arm`, verify self-hosted ARM64 rebuilds, and prove byte-for-byte MIR parity against `x86_64-linux` `rattle`.

Non-goals: modifying `snek` CLI/cache rules (owned by [`/quest/m19/snek-multi-arch-proving`](/quest/m19/snek-multi-arch-proving.md)) or replacing `x86_64-linux` `bootstrap.sh`.

## Plan

- **ARM64 compiler build pipeline (`rattle/bootstrap-arm64.sh` or arch-aware `rattle/bootstrap.sh`):**
  - Export the 209-crate MIR + `antt.shims` of `compiler/cli/rattle` (initially seeded once from `x86_64-linux` `rattle`, and thereafter self-hosted directly by running the ARM64 `rattle` binary on `azure-arm`).
  - Build `antt-facade` + `antt.shims` as a static library on `aarch64-unknown-linux-gnu` (using stable `rustc`, without the x86-64 `memory.rs` override per [`kixel-ai/rattle#1`](https://github.com/kixel-ai/rattle/issues/1), and embedding `--build-id=sha1` for AnTT cache keying).
  - Compile the 209-crate compiler MIR with `mir2llvm` (parallel CGUs at `-O2`/`-O3` on `azure-arm`), link against `libantt_facade.a` + the hosted C runtime via `ld.lld`, and also build `mirtext`, `interpret`, `join`, `random_program`, and `rattle/lines` through the same `mir2llvm` hosted path (`rattle/steps.py` / `rattle/lines/make.py`).
- **ARM64 `stdlib-<sha>.tar.zst` bundle (`rattle/stdlib.sh`):**
  - Because AnTT keys `.oantt` caches by linker `--build-id`, run `rattle/stdlib.sh` natively on `azure-arm` with the new ARM64 `rattle` binary to check `checked_logic`, `checked_linux_logic`, and prove `core`, `os`, `access`, `heap`, `global`, `alloc`, and `std`, producing a deterministic `aarch64-linux` `stdlib-<sha>.tar.zst` tarball.
- **Verification (proven vs tested):**
  - **Proven:** 64-bit MIR of `core..std` and every proved `rattle2` crate (checked by AnTT identically to x86-64).
  - **Tested (critical parity gate before cutover):**
    1. **Self-hosting loop:** use the ARM64 `rattle` binary on `azure-arm` to dump MIR + `antt.shims` of `compiler/cli/rattle`, recompile via `mir2llvm`, and verify the rebuilt binary produces identical MIR.
    2. **Cross-arch MIR byte-parity:** run `rattle` (`interface`, `bodies`, `contracts`, `theorem`, `typing`, `verdict --mir`) + `mirtext` + `interpret` on `azure-arm` and compare the produced `.rpkg` JSON, `cases.txt`, and `lines` outputs **byte-for-byte** against `x86_64-linux` across a representative and full crate sweep (`spike`, `boundary`, `kongest`, `moq_wire`, `kuic_endpoint`, `moq_session`, and all `rattle/*/mir/rpkg.sha256` crates).
    3. Measure wall time of `stdlib.sh` and representative crate proofs (`spike`, `kongest`, `moq_session`) on `azure-arm` vs `azure-x64`.

## Required

- [/quest/m19/mir2llvm-hosted-runtime](/quest/m19/mir2llvm-hosted-runtime.md)
- [/quest/m19/mir2llvm-parallel-cgus-and-rust-shims](/quest/m19/mir2llvm-parallel-cgus-and-rust-shims.md)

## Waiting

- kixel-ai/rattle: [kixel-ai/rattle#1](https://github.com/kixel-ai/rattle/issues/1) (portable `aarch64-linux` `bootstrap/image` / `antt-facade` build and compiler MIR export) merged on `kixel-ai/rattle` `main` (verify via `gh issue view 1 -R kixel-ai/rattle`)

## Related

- [Enable native `aarch64-linux` proving in `snek` and Nix](/quest/m19/snek-multi-arch-proving.md) - wires these ARM64 bundles into `snek` and `just ci`

## Hosts

- linux
- aarch64 - builds ARM64 `rattle`, `stdlib`, and runs self-hosting + parity checks on `azure-arm`
- x86_64 - seeds initial compiler MIR and provides the byte-parity reference
