//! Builds and runs hosted Rattle packages with `mir2llvm` on non-x86-64 hosts.
//!
//! Rattle's proof ends at MIR. The lowering, LLVM code generation and C hosted runtime are tested
//! at their call sites and are deliberately kept out of the proof claims.

use anyhow::{Context, Result, bail, ensure};
use mir2llvm::{Options, Target, hosted, tools};
use rattle_ir::pkg;
use snek::Digest;
use std::fs;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

/// The LLVM major version used by this repository's `mir2llvm` tests and Nix shell.
pub(crate) const LLVM_MAJOR: u32 = 23;
const LIMIT: Duration = Duration::from_secs(120);

/// The target for which this process can execute a hosted Rattle program.
pub(crate) fn host_target() -> Result<Target> {
    let target = Target::host().context("this host has no supported mir2llvm target")?;
    ensure!(
        matches!(target, Target::LinuxArm64),
        "hosted mir2llvm execution is only available on Linux ARM64 until the Darwin runtime lands, not {}",
        target.name()
    );
    Ok(target)
}

/// Whether this binary should use the hosted backend for executable-running paths.
pub(crate) const fn use_hosted() -> bool {
    !cfg!(all(target_os = "linux", target_arch = "x86_64"))
}

/// Checks the tools only on the path that is about to compile native code.
pub(crate) fn check_tools() -> Result<()> {
    let mut missing = Vec::new();
    for name in ["clang", "opt", "llc"] {
        let mut command = Command::new(name);
        match command.arg("--version").output() {
            Ok(output) if output.status.success() => {
                let text = String::from_utf8_lossy(&output.stdout);
                let version = text
                    .lines()
                    .find_map(|line| line.split("version ").nth(1))
                    .and_then(|it| it.split('.').next())
                    .and_then(|it| it.parse::<u32>().ok());
                if version != Some(LLVM_MAJOR) {
                    missing.push(format!(
                        "{name} (LLVM {}, found {})",
                        LLVM_MAJOR,
                        version.map_or_else(|| "an unknown version".into(), |it| it.to_string())
                    ));
                }
            }
            Ok(output) => missing.push(format!(
                "{name} (LLVM {LLVM_MAJOR}, exited {})",
                output.status
            )),
            Err(error) => missing.push(format!("{name} (LLVM {LLVM_MAJOR}, {error})")),
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    bail!(
        "mir2llvm hosted executable compilation needs LLVM {LLVM_MAJOR} `clang`, `opt`, and `llc`; {}. Install the pinned LLVM toolchain or enter `nix develop .#llvm`",
        missing.join(", ")
    )
}

/// A content-addressed hosted executable builder.
pub(crate) struct Builder {
    target: Target,
    cache: PathBuf,
}

impl Builder {
    pub(crate) fn new(cache: PathBuf) -> Result<Self> {
        Ok(Self {
            target: host_target()?,
            cache,
        })
    }

    /// Compiles a hosted package and returns its executable. A matching cache entry uses no LLVM.
    pub(crate) fn build(
        &self,
        package: &[u8],
        entry: &str,
        level: u32,
        force: bool,
    ) -> Result<PathBuf> {
        let key = Digest::of_parts([
            b"snek hosted mir2llvm v2",
            package,
            entry.as_bytes(),
            self.target.triple().as_bytes(),
            LLVM_MAJOR.to_string().as_bytes(),
            level.to_string().as_bytes(),
            mir2llvm::RUNTIME.as_bytes(),
            hosted::RUNTIME.as_bytes(),
        ]);
        let folder = self.cache.join(key.to_string());
        let executable = folder.join("program");
        if !force && executable.is_file() {
            return Ok(executable);
        }
        check_tools()?;
        fs::create_dir_all(&self.cache)?;
        let temporary = self
            .cache
            .join(format!(".{}.{}.tmp", key, std::process::id()));
        if temporary.exists() {
            fs::remove_dir_all(&temporary)?;
        }
        fs::create_dir_all(&temporary)?;
        // `snek`'s verdict step emits the ordinary `mirtext program` JSON. Helper rebuild
        // packages may use `rattle/hosted` JSON because they cross an `extern "Rust"` boundary.
        // Accept both formats while keeping the format-specific readers strict.
        let program = pkg::program(package)
            .or_else(|_| pkg::hosted(package))
            .map_err(|it| anyhow::anyhow!(it))?;
        let options = Options {
            target: self.target,
            facts: mir2llvm::Facts::ALL,
            ..Options::default()
        };
        let mut modules =
            vec![hosted::translate(&program, entry, &options).map_err(|it| anyhow::anyhow!(it))?];
        if modules.iter().any(|it| it.needs_wide) {
            modules.push(mir2llvm::wide(&options).map_err(|it| anyhow::anyhow!(it))?);
        }
        let count = NonZeroUsize::new(1).expect("one is nonzero");
        let objects = mir2llvm::units::objects(&modules, &temporary, level, &options, count, LIMIT)
            .map_err(|it| anyhow::anyhow!(it))?;
        let compile_c = |name: &str, source: &str| -> Result<PathBuf> {
            let source_path = tools::save(temporary.join(format!("{name}.c")), source)
                .map_err(|it| anyhow::anyhow!(it))?;
            let object = temporary.join(format!("{name}.o"));
            let mut clang = tools::clang(self.target);
            clang.args([
                "-std=c23", "-O2", "-Wall", "-Wextra", "-Werror", "-c", "-fPIC", "-pthread",
            ]);
            clang.arg(&source_path).arg("-o").arg(&object);
            tools::run_within(&mut clang, LIMIT).map_err(|it| anyhow::anyhow!(it))?;
            Ok(object)
        };
        let hosted_o = compile_c("hosted", hosted::RUNTIME)?;
        let runtime_o = compile_c("runtime", mir2llvm::RUNTIME)?;
        let mut link = tools::clang(self.target);
        link.args(["-pthread", "-lm"])
            .args(&objects)
            .arg(&runtime_o)
            .arg(&hosted_o)
            .arg("-o")
            .arg(temporary.join("program"));
        tools::run_within(&mut link, LIMIT).map_err(|it| anyhow::anyhow!(it))?;
        if folder.exists() && !force {
            fs::remove_dir_all(&temporary)?;
            return Ok(executable);
        }
        if folder.exists() {
            let old = self
                .cache
                .join(format!(".{}.{}.old", key, std::process::id()));
            if old.exists() {
                fs::remove_dir_all(&old)?;
            }
            fs::rename(&folder, &old)?;
            if let Err(error) = fs::rename(&temporary, &folder) {
                let _ = fs::rename(&old, &folder);
                let _ = fs::remove_dir_all(&temporary);
                return Err(error.into());
            }
            fs::remove_dir_all(old)?;
        } else {
            if let Err(error) = fs::rename(&temporary, &folder) {
                if executable.is_file() {
                    let _ = fs::remove_dir_all(&temporary);
                    return Ok(executable);
                }
                return Err(error.into());
            }
        }
        Ok(executable)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn hosted_selection_keeps_x86_native_default() {
        assert_eq!(
            use_hosted(),
            !cfg!(all(target_os = "linux", target_arch = "x86_64"))
        );
    }

    #[test]
    fn missing_tools_name_the_required_version() {
        let _ = LLVM_MAJOR;
        assert!(
            check_tools().is_ok() || check_tools().unwrap_err().to_string().contains("LLVM 23")
        );
    }
}
