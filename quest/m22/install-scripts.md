# [S] POSIX shell and Windows PowerShell installers

## Goal

Add checksum-verified one-line installers served at `https://snek.kixel.me/install.sh` (macOS Apple Silicon, Linux x86-64/ARM64) and `https://snek.kixel.me/install.ps1` (Windows x86-64) with full offline unit/smoke tests in CI.

Non-goals: linking the new installers on `site/public/index.html` before `snek-v0.4.0` ships Windows `.zip` and all package channels (handled in [`website-downloads-and-getting-started.md`](/quest/m22/website-downloads-and-getting-started.md)), or adding Intel macOS / ARM64 Windows release binaries.

## Plan

- **POSIX installer (`site/public/install.sh`):**
  - Strictly portable POSIX `/bin/sh` (`set -eu`, checked with `shellcheck`) modeled after `kixel-ai/quest`'s `quest-installer.sh` and `moq-dev/moq`'s `moq.sh`:
    - Detects OS/arch (`Darwin arm64` -> `aarch64-darwin`, `Linux x86_64` -> `x86_64-linux`, `Linux aarch64|arm64` -> `aarch64-linux`). On unsupported hosts (e.g. Intel Mac `Darwin x86_64`, 32-bit Linux), exits non-zero with a clear message pointing to Nix (`nix profile add github:kixel-ai/snek`) or building from source.
    - Options: `--version X.Y.Z` (or `SNEK_VERSION`, default `latest` via `https://github.com/kixel-ai/snek/releases/latest/download`), `--dir DIR` (or `SNEK_INSTALL_DIR`, default `$HOME/.local/bin`), and `SNEK_DOWNLOAD_URL` override (supporting `file://` for offline tests).
    - Downloads `snek-<platform>.tar.gz` and `SHA256SUMS` over HTTPS (`curl --proto '=https' --tlsv1.2 -fsSL`, falling back to `wget` if `curl` is absent), verifies SHA-256 (`sha256sum` or `shasum -a 256`) fail-closed before unpacking, extracts `snek` into a temporary staging directory, and atomically installs it (`mv`) with `0755` permissions.
    - Prints the installed version (`snek --version`), notes whether `snek` can prove on this host (`snek toolchain --can-prove`), reminds the user to add `$dir` to `PATH` when absent, and prints the next command (`snek toolchain` / `snek init`).
- **Windows PowerShell installer (`site/public/install.ps1`):**
  - Supports `x86_64-windows` (`AMD64`; fails clearly on unsupported architectures).
  - Supports `-Version` / `$env:SNEK_VERSION`, `-InstallDir` / `$env:SNEK_INSTALL_DIR` (default `%LOCALAPPDATA%\snek\bin`), and `$env:SNEK_DOWNLOAD_URL` for offline tests.
  - Downloads `snek-x86_64-windows.zip` and `SHA256SUMS` over TLS 1.2+, verifies SHA-256 via `Get-FileHash -Algorithm SHA256` fail-closed, extracts `snek.exe` into a temp dir, moves into place, adds the install dir to the user `Path` environment variable if not already present (without duplicating entries), and prints `snek.exe --version`.
- **Tests & CI gate:**
  - Add offline test harness (`packaging/tests/install.test.sh` and `packaging/tests/install.test.ps1`) staging fake `snek-<platform>.tar.gz` / `snek-x86_64-windows.zip` + `SHA256SUMS` (valid, corrupted checksum, missing checksum, unsupported arch, custom `--dir`, `--version`, `PATH` hint) and wire the Unix test into `quest.toml` / `just ci` so regressions block merges.
- **Verification (tested only):** `shellcheck` + offline `install.test.sh` pass in `just ci`, and PowerShell syntax/offline checks pass on Windows (or `pwsh`). Note that `site/public/install.sh` works immediately against published `snek-v0.2.0`/`snek-v0.3.0` Unix tarballs; `install.ps1` targets `snek-x86_64-windows.zip` introduced by `snek-v0.4.0`.

## Related

- [Native `.deb`, `.rpm`, Windows `.zip`, Homebrew formula template, and Nix default package](/quest/m22/packaging-deb-rpm-zip-and-brew-formula.md) - produces `snek-x86_64-windows.zip` and `SHA256SUMS`
- [Live install-check CI across all distribution channels](/quest/m22/live-install-check-ci.md) - tests live `install.sh` and `install.ps1` downloads after each release
- [Publish website download links, install tabs, and getting-started docs](/quest/m22/website-downloads-and-getting-started.md) - adds `install.sh` and `install.ps1` commands to `snek.kixel.me`
