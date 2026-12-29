//! A Cargo driver brings the target's SDK and its own native dependencies.
//! Keep both out of the SDK-free linker's system tables.
use super::{Library, Result, import};
use crate::tools::{self, run_within, save};
use crate::{Options, Target};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Default)]
pub(super) struct Drivers {
    pub archives: Vec<PathBuf>,
    bitcode: Vec<PathBuf>,
    flags: Vec<String>,
}

impl Target {
    fn rust(self) -> Result<&'static str> {
        Ok(match self {
            Self::MacX64 => "x86_64-apple-darwin",
            Self::MacArm64 => "aarch64-apple-darwin",
            Self::IosArm64 => "aarch64-apple-ios",
            Self::IosSimulatorArm64 => "aarch64-apple-ios-sim",
            Self::AndroidX64 => "x86_64-linux-android",
            Self::AndroidArm64 => "aarch64-linux-android",
            Self::Wasm32 => return Err("native drivers require a 64-bit target".into()),
            _ => self.triple(),
        })
    }

    fn apple_tool(self, tool: &str) -> Command {
        let sdk = match self {
            Self::IosArm64 => "iphoneos",
            Self::IosSimulatorArm64 => "iphonesimulator",
            _ => "macosx",
        };
        let mut command = Command::new("xcrun");
        command.args(["--sdk", sdk, tool]);
        command
    }

    fn sdk_linker(self) -> Result<Command> {
        let triple = self.rust()?;
        let key = format!(
            "CARGO_TARGET_{}_LINKER",
            triple.to_uppercase().replace('-', "_")
        );
        if self.is_apple() {
            let mut clang = self.apple_tool("clang");
            clang.args(["-target", self.triple()]);
            return Ok(clang);
        }
        let mut link = match std::env::var_os(&key) {
            Some(linker) => Command::new(linker),
            None if self.is_windows() => Command::new("lld-link"),
            None if self.is_android() => Command::new(format!("{triple}26-clang")),
            None => {
                let mut clang = Command::new("clang");
                clang.args(["-target", triple]);
                clang
            }
        };
        if self.is_windows() {
            link.args(["/nologo", "/brepro", "/dll", "/defaultlib:msvcrt"]);
            link.arg(if self.is_arm() {
                "/machine:arm64"
            } else {
                "/machine:x64"
            });
        }
        Ok(link)
    }
}

impl Library<'_> {
    pub(super) fn compile_drivers(&self, target: Target, work: &Path) -> Result<Drivers> {
        let mut drivers = Drivers::default();
        for (index, relative) in self.drivers.iter().enumerate() {
            let manifest = self
                .root
                .join(relative)
                .canonicalize()
                .map_err(|e| format!("{}: {e}", relative.display()))?;
            if !manifest.starts_with(self.root) || !manifest.ends_with("Cargo.toml") {
                return Err(format!(
                    "driver {} must name a Cargo.toml in the checkout",
                    relative.display()
                ));
            }
            // Isolate Cargo outputs from both the pack staging directory and other
            // libraries with the same target name. Cargo serializes concurrent builds.
            let dir = self.root.join(".tmp/ffi-drivers").join(relative);
            let mut cargo = Command::new("cargo");
            cargo
                .current_dir(self.root)
                .args([
                    "rustc",
                    "--locked",
                    "--release",
                    "--lib",
                    "--message-format=json",
                ])
                .arg("--manifest-path")
                .arg(&manifest)
                .arg("--target-dir")
                .arg(&dir)
                .args([
                    "--target",
                    target.rust()?,
                    "--",
                    "--print=native-static-libs",
                ])
                .arg(format!("--remap-path-prefix={}=/snek", self.root.display()));
            if target.is_windows() {
                // MSVC has no relocatable link. Have the very same rustc invocation
                // emit the single LTO unit of its staticlib for the COFF archive.
                let bc = work.join(format!("driver{index}.bc"));
                cargo
                    .env("CARGO_PROFILE_RELEASE_LTO", "fat")
                    .env("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "1")
                    .arg(format!("--emit=llvm-bc={}", bc.display()));
                drivers.bitcode.push(bc);
            }
            let output = run_within(&mut cargo, self.limit)?;
            let mut archive = None;
            let mut flags = None;
            for line in output.lines() {
                let message: Value =
                    serde_json::from_str(line).map_err(|e| format!("Cargo output: {e}"))?;
                if message["manifest_path"].as_str().map(Path::new) != Some(&manifest) {
                    continue;
                }
                if let Some(text) = message["message"]["message"]
                    .as_str()
                    .and_then(|it| it.strip_prefix("native-static-libs: "))
                {
                    flags = Some(
                        text.split_whitespace()
                            .map(str::to_owned)
                            .collect::<Vec<_>>(),
                    );
                }
                if message["reason"] == "compiler-artifact"
                    && message["target"]["crate_types"] == serde_json::json!(["staticlib"])
                {
                    archive = message["filenames"][0].as_str().map(PathBuf::from);
                }
            }
            let archive = archive.ok_or_else(|| {
                format!(
                    "{} must build a [lib] with crate-type = [\"staticlib\"]",
                    manifest.display()
                )
            })?;
            drivers.archives.push(archive);
            drivers.flags.extend(flags.ok_or_else(|| {
                format!(
                    "Cargo didn't report native-static-libs for {}",
                    manifest.display()
                )
            })?);
        }
        Ok(drivers)
    }

    /// Produce one object for the archive. A version script alone doesn't hide
    /// symbols from another static library in the same executable.
    pub(super) fn combine(
        &self,
        options: &Options,
        work: &Path,
        drivers: &Drivers,
    ) -> Result<PathBuf> {
        let target = options.target;
        let output = work.join("filtered.o");
        let run = |tool: &mut Command| run_within(tool.current_dir(work), self.limit);
        let prefix = if target.is_apple() { "_" } else { "" };
        let public: String = self
            .exports
            .iter()
            .map(|it| format!("{prefix}{it}\n"))
            .collect();
        save(work.join("public"), &public)?;
        if target.is_windows() {
            run(Command::new("llvm-link")
                .args(["--only-needed", "only.bc"])
                .args(&drivers.bitcode)
                .args(["-o", "combined.bc"]))?;
            let mut opt = tools::passes(
                "internalize,globaldce",
                Path::new("combined.bc"),
                Path::new("private.bc"),
            );
            run(opt.arg("-internalize-public-api-file=public"))?;
            run(&mut tools::llc(
                Path::new("private.bc"),
                self.level,
                &output,
            ))?;
            return Ok(output);
        }

        let mut partial = if target.is_apple() {
            let (platform, version) = target.apple_version();
            let arch = if target.is_arm() { "arm64" } else { "x86_64" };
            let mut ld = target.apple_tool("ld");
            ld.env("ZERO_AR_DATE", "1").args([
                "-arch",
                arch,
                "-platform_version",
                platform,
                version,
                version,
            ]);
            ld
        } else {
            Command::new("ld.lld")
        };
        run(partial
            .args(["-r", "whole.o"])
            .args(&drivers.archives)
            .args(["-o", "combined.o"]))?;

        // Rust's std carries bitcode even in native archives. cgo rejects
        // archives containing LTO sections. The linked machine code is final.
        let mut filter = Command::new("llvm-objcopy");
        filter.arg("--keep-global-symbols=public");
        if target.is_apple() {
            filter.args([
                "--remove-section=__LLVM,__bitcode",
                "--remove-section=__LLVM,__cmdline",
            ]);
        } else {
            filter.args(["--remove-section=.llvmbc", "--remove-section=.llvmcmd"]);
        }
        if !options.has_debug {
            filter.arg("--strip-debug");
        }
        run(filter.arg("combined.o").arg(&output))?;
        Ok(output)
    }

    pub(super) fn link_sdk(
        &self,
        options: &Options,
        folder: &Path,
        drivers: &Drivers,
    ) -> Result<PathBuf> {
        let (target, name) = (options.target, self.name);
        let mut link = target.sdk_linker()?;
        link.current_dir(folder);
        let file = if target.is_windows() {
            let file = format!("{name}.dll");
            link.arg("work/whole.o").args(&drivers.archives);
            self.add_dlls(&mut link, target, folder)?;
            link.args(self.exports.iter().map(|it| format!("/export:{it}")));
            link.arg(format!("/out:{file}"))
                .arg(format!("/implib:{}", import(Path::new(&file)).display()));
            if options.has_debug {
                link.args(["/debug", "/opt:ref", "/pdbsourcepath:."])
                    .arg(format!("/pdbaltpath:{name}.pdb"));
            }
            file
        } else if target.is_apple() {
            let file = format!("lib{name}.dylib");
            link.env("ZERO_AR_DATE", "1")
                .args([
                    "-dynamiclib",
                    "-Wl,-dead_strip",
                    "-Wl,-exported_symbols_list,work/public",
                    "-install_name",
                ])
                .arg(format!("@rpath/{file}"));
            for symbol in self.host.iter().chain(&self.may_take) {
                link.arg(format!("-Wl,-U,_{symbol}"));
            }
            if options.is_sanitized {
                link.arg("-fsanitize=address");
            }
            link.arg("work/whole.o")
                .args(&drivers.archives)
                .args(["-o", &file]);
            file
        } else {
            let file = format!("lib{name}.so");
            let public: String = self.exports.iter().map(|it| format!(" {it};")).collect();
            save(
                folder.join("work/exports.map"),
                &format!("{{ global:{public} local: *; }};\n"),
            )?;
            link.env_remove("NIX_LDFLAGS")
                .env("NIX_DONT_SET_RPATH", "1")
                .args([
                    "-shared",
                    "-Wl,--version-script=work/exports.map",
                    "-Wl,--gc-sections",
                ])
                .arg(format!("-Wl,-soname,{file}"));
            if self.host.is_empty() && self.may_take.is_empty() && !options.is_sanitized {
                link.arg("-Wl,-z,defs");
            }
            if target.is_android() {
                link.arg("-Wl,-z,max-page-size=16384");
            }
            // Let the SDK linker select archive members and COMDAT groups
            // itself, including constructor pairs from sanitizer runtimes.
            link.arg("work/whole.o")
                .args(&drivers.archives)
                .args(["-o", &file]);
            file
        };
        run_within(link.args(&drivers.flags), self.limit)?;
        // Consumers of the static archive need the same system libraries in
        // the same order. Keep this beside the target's other build outputs.
        save(folder.join("native-libs"), &drivers.flags.join(" "))?;
        Ok(folder.join(file))
    }

    pub(super) fn check_shared(&self, target: Target, path: &Path) -> Result<()> {
        let mut inspect = if target.is_windows() {
            let mut command = Command::new("llvm-readobj");
            command.arg("--coff-exports");
            command
        } else {
            let mut command = Command::new("llvm-nm");
            command.args(["--defined-only", "--extern-only", "--format=just-symbols"]);
            if !target.is_apple() {
                command.arg("--dynamic");
            }
            command
        };
        let text = run_within(inspect.arg(path), self.limit)?;
        let names = text.lines().filter_map(|line| {
            let name = line.trim();
            if target.is_windows() {
                name.strip_prefix("Name: ")
            } else if target.is_apple() {
                Some(name.strip_prefix('_').unwrap_or(name))
            } else {
                Some(name)
            }
        });
        self.check_names(names.map(str::to_owned).collect())
    }
}
