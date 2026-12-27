//! Builds and runs hosted Rattle packages with `mir2llvm` on non-x86-64 hosts.
//!
//! Rattle's proof ends at MIR. The lowering, LLVM code generation and C hosted runtime are tested
//! at their call sites and are deliberately kept out of the proof claims.

use anyhow::{Context, Result, bail, ensure};
use mir2llvm::{Options, Target, hosted, tools};
use rattle_ir::pkg;
use snek::Digest;
use std::fs;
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
        let mut command = if name == "clang" {
            std::env::var_os("MIR2LLVM_CLANG")
                .map(Command::new)
                .unwrap_or_else(|| Command::new(name))
        } else {
            Command::new(name)
        };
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
    pub(crate) fn build(&self, package: &[u8], entry: &str) -> Result<PathBuf> {
        let key = Digest::of_parts([b"snek hosted mir2llvm v1", package, entry.as_bytes()]);
        let folder = self.cache.join(key.to_string());
        let executable = folder.join("program");
        if executable.is_file() {
            return Ok(executable);
        }
        check_tools()?;
        fs::create_dir_all(&folder)?;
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
        let module =
            hosted::translate(&program, entry, &options).map_err(|it| anyhow::anyhow!(it))?;
        let ll = tools::save(folder.join("program.ll"), &module.text)
            .map_err(|it| anyhow::anyhow!(it))?;
        let bc = folder.join("program.bc");
        tools::run_within(&mut tools::passes("default<O3>", &ll, &bc), LIMIT)
            .map_err(|it| anyhow::anyhow!(it))?;
        let object = folder.join("program.o");
        tools::run_within(&mut tools::llc(&bc, 3, &object), LIMIT)
            .map_err(|it| anyhow::anyhow!(it))?;
        let hosted_c = tools::save(folder.join("hosted.c"), hosted::RUNTIME)
            .map_err(|it| anyhow::anyhow!(it))?;
        let hosted_o = folder.join("hosted.o");
        tools::run_within(
            &mut tools::compile(&hosted_c, self.target, false, &hosted_o),
            LIMIT,
        )
        .map_err(|it| anyhow::anyhow!(it))?;
        let runtime_c = tools::save(folder.join("runtime.c"), mir2llvm::RUNTIME)
            .map_err(|it| anyhow::anyhow!(it))?;
        let runtime_o = folder.join("runtime.o");
        tools::run_within(
            &mut tools::compile(&runtime_c, self.target, false, &runtime_o),
            LIMIT,
        )
        .map_err(|it| anyhow::anyhow!(it))?;
        let mut link = tools::clang(self.target);
        link.args(["-pthread", "-lm"])
            .arg(&object)
            .arg(&runtime_o)
            .arg(&hosted_o)
            .arg("-o")
            .arg(&executable);
        tools::run_within(&mut link, LIMIT).map_err(|it| anyhow::anyhow!(it))?;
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
