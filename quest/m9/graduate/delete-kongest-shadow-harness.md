# [S] Delete non-graduating kongest Rust facade, parity harness, and drift pin

## Goal

Remove the non-graduating `kongest` shadow Rust facade, `moq` lockstep/replace harness, `parity/kongest` workspace, and `moq.kongest` drift pin (`rattle/kongest/facade`, `generated/kongest`, `parity/kongest`, `rattle/kongest.sh`, `[oracle.files."moq.kongest"]`, and `[upstream.moq.pins].kongest`), keeping only the pure internal Rattle library crates `rattle/kongest` and `rattle/rand_pcg` until `kuic_*` and `webrtc_rate` evacuate in Wave 2.

Non-goals: deleting `rattle/kongest` or `rattle/rand_pcg` yet (13 `kuic_*` crates and `webrtc_rate` in `rattle/` still depend on `kongest`), or re-filing `moq-dev/moq#14291` (closed `NOT_PLANNED`; [`rattle/kongest/README.md`](/rattle/kongest/README.md#inside-moq) already concluded `moq` keeps its own Rust `kongest`).

## Plan

Decided 2026-12-27 (maintainer, `/quest-plan`):
- ✅ Delete non-graduating shadow-port harnesses like `kongest` instead of chasing upstream drift or keeping them in Wave 1 retirement queues, while leaving the internal `rattle/kongest` + `rattle/rand_pcg` libraries intact only as long as ungraduated `kuic_*` / `webrtc_rate` crates depend on them (rejected: keeping `parity/kongest` and `moq.kongest` drift tracking alive indefinitely; breaking `kuic_*` by deleting `rattle/kongest` prematurely).

Implementation steps:

- Delete [`rattle/kongest/facade`](/rattle/kongest/facade), [`generated/kongest`](/generated/kongest), [`parity/kongest`](/parity/kongest), and [`rattle/kongest.sh`](/rattle/kongest.sh).
- Preserve stand-in recording for `kio` and `rand_pcg`: `rattle/kongest.sh` is currently the only script that runs `rattle/parity` to regenerate `parity/stand_ins.txt` (tested by the workspace `parity` crate). Extract that 4-line `rattle/parity` recording flow into a small `rattle/stand_ins.sh` (or a `just stand-ins` recipe in [`just/parity.just`](/just/parity.just)) so `parity/stand_ins.txt` stays regenerable until `kio` graduates in `retire-moq-auth` and `rand_pcg` evacuates in Wave 2.
- Move `rs/kio/src/clock/instant.rs` in [`rattle/kio/snek.toml`](/rattle/kio/snek.toml) from `[oracle.files."moq.kongest"]` to `[oracle.files."moq.wire"]` (updating its git blob hash to the `moq.wire` commit) **before** deleting `kongest = "..."` from `[upstream.moq.pins]` in root [`snek.toml`](/snek.toml), and remove `[oracle.files."moq.kongest"]` from [`rattle/kongest/snek.toml`](/rattle/kongest/snek.toml), so manifest pin resolution (`snek/src/manifest.rs`) stays valid.
- Remove the `kongest` and `moq` recipes from [`just/parity.just`](/just/parity.just), remove the `parity/kongest/Cargo.toml` / `moq.kongest` pin check in [`snek/src/repo/test.rs`](/snek/src/repo/test.rs), and remove `"kongest"` from the 32-bit test list in [`snek/src/testing/targets/test.rs`](/snek/src/testing/targets/test.rs).
- Update [`rattle/kongest/README.md`](/rattle/kongest/README.md): remove `facade` from `<!-- proven: facade -->`, remove the `kongest decides the same as moq's own` row from the `<!-- proven -->` catalog block (so `just docs` stops advertising live moq parity in root [`README.md`](/README.md)), drop the deleted `just kongest` / `generated/kongest` references, and either delete or explicitly mark the `Inside moq` section as historical at commit `e54eebe` (noting `rattle/kongest` stays only as an internal library dependency of `kuic_*` and `webrtc_rate` until Wave 2). Update [`docs/development.md`](/docs/development.md), [`docs/testing.md`](/docs/testing.md), [`Cargo.lock`](/Cargo.lock), and run `just docs` to refresh [`README.md`](/README.md).
- **Verification (proven vs tested):**
  - **Proven:** `rattle/kongest` 64-bit MIR remains proven as a dependency of `kuic_*` and `webrtc_rate` (`just prove --check`).
  - **Tested only:** run `just docs`, `just ci`, verify `cargo test -p parity` still passes and `parity/stand_ins.txt` regenerates cleanly, and verify `just drift` no longer lists `moq.kongest`.

## Related

- [Graduate proven crates into owning repositories](/quest/m9/graduate/README.md) - wave-based shadow-port evacuation policy

## Hosts

- linux - from fetched MIR, or `x86_64` Linux if dependent proofs rerun
