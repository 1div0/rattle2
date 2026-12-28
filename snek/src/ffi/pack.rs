//! Deterministic distribution of the files emitted by `snek ffi`.
//!
//! The package formats themselves are deliberately kept in the small Python builder in
//! `ffi/release`.  This module owns the repository-facing part of the operation.  It resolves
//! the same library that the binding command resolves, materializes every requested language,
//! builds native libraries from committed MIR when they are available, and passes the attested
//! inputs to the builder.

use super::{Language, Task};
use crate::repo::Repo;
use anyhow::{Context, Result, anyhow, bail, ensure};
use snek::manifest::{Manifest, name_of};
use snek_ffi::Caller;
use snek_ffi::lock::Lock;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const LANGUAGES: [Language; 8] = [
    Language::Python,
    Language::Swift,
    Language::Kotlin,
    Language::C,
    Language::Cpp,
    Language::Go,
    Language::Node,
    Language::ReactNative,
];

pub(super) fn run(program: &str, requested: Vec<Language>, out: Option<PathBuf>) -> Result<()> {
    let repo = Repo::find()?;
    ensure!(
        git(&repo.root, ["status", "--porcelain"])?
            .trim()
            .is_empty(),
        "snek ffi pack requires a clean checkout"
    );
    let commit = git(&repo.root, ["rev-parse", "HEAD"])?;
    let manifest = repo.manifest()?;
    let folder = resolve(&repo, &manifest, program)?;
    let languages = if requested.is_empty() {
        LANGUAGES.to_vec()
    } else {
        requested
    };
    let caller = languages
        .iter()
        .find(|it| !matches!(it, Language::Web))
        .map(Language::caller)
        .unwrap_or(Caller::JavaScript);
    let library = snek_ffi::read(&folder, caller)
        .map_err(|it| anyhow!(it))
        .with_context(|| format!("read FFI library {}", folder.display()))?;
    let mut seen = BTreeSet::new();
    for language in &languages {
        ensure!(
            seen.insert(language_name(*language)),
            "language requested twice"
        );
    }

    let package_name = library.name.clone();
    let source = cargo_manifest(&repo, &folder, &library.name)?;
    let package_version = cargo_version(&source)?;
    let is_default_output = out.is_none();
    let output = out.unwrap_or_else(|| {
        repo.root
            .join(".tmp/ffi-pack")
            .join(program.replace('/', "_"))
            .join(&package_version)
    });
    let output = if output.is_absolute() {
        output
    } else {
        std::env::current_dir()?.join(output)
    };
    if output.exists() {
        if !is_default_output {
            ensure!(
                output.is_dir() && output.read_dir()?.next().is_none(),
                "--out {} must be an empty directory",
                output.display()
            );
        } else {
            fs::remove_dir_all(&output).with_context(|| output.display().to_string())?;
        }
    }
    let bindings = output.join("bindings");
    fs::create_dir_all(&bindings)
        .with_context(|| format!("create binding staging {}", bindings.display()))?;

    // Reuse the ordinary generator.  It writes the generated Rattle crate beside the binding
    // files when `--out` is supplied, so this does not dirty the caller's checkout.
    let native_languages: Vec<_> = languages
        .iter()
        .copied()
        .filter(|it| !matches!(it, Language::Web))
        .collect();
    let allow_breaking = languages.iter().any(|it| {
        matches!(
            it,
            Language::C | Language::Cpp | Language::Go | Language::Swift
        )
    });
    if !native_languages.is_empty() {
        super::run(Task {
            programs: vec![program.to_owned()],
            lang: native_languages,
            out: Some(bindings.clone()),
            lock: false,
            check: true,
            breaking: allow_breaking
                && breaking_allowed(&repo, &folder, &library, &source, &package_version)?,
        })
        .with_context(|| format!("generate bindings for {program}"))?;
    }

    if languages.iter().any(|it| matches!(it, Language::Web)) {
        build_web(&library.api.crates, &bindings.join("web"))?;
    }

    let libraries = output.join("libraries");
    fs::create_dir_all(&libraries)
        .with_context(|| format!("create library staging {}", libraries.display()))?;
    build_native(&repo, &package_name, &languages, &libraries)?;
    if languages.iter().any(|it| matches!(it, Language::Kotlin)) {
        build_kotlin(&bindings, &libraries.join("kotlin"), &repo.root)?;
    }

    let rattle_commit = root_rattle_commit(&repo.root)?;
    let mir = mir_inputs(&repo, &manifest, &library, &languages)?;
    let mut command = Command::new("nix");
    command
        .arg("develop")
        .arg(".#llvm")
        .arg("--command")
        .arg("python3")
        .arg(repo.root.join("ffi/release/package.py"))
        .arg("--source")
        .arg(source.parent().unwrap_or(&folder))
        .arg("--bindings")
        .arg(&bindings)
        .arg("--libraries")
        .arg(&libraries)
        .arg("--out")
        .arg(&output)
        .arg("--name")
        .arg(&package_name)
        .arg("--version")
        .arg(&package_version)
        .arg("--commit")
        .arg(commit.trim())
        .arg("--rattle-commit")
        .arg(rattle_commit.trim());
    for (name, path) in mir {
        command
            .arg("--mir")
            .arg(format!("{name}={}", path.display()));
    }
    for language in &languages {
        command.arg("--lang").arg(language_name(*language));
    }
    let result = command.output().context("start ffi release builder")?;
    if !result.status.success() {
        return Err(anyhow!(
            "ffi release builder failed:\n{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    print!("{}", String::from_utf8_lossy(&result.stdout));
    println!(
        "packed {} {} at {}",
        package_name,
        package_version,
        output.display()
    );
    Ok(())
}

fn breaking_allowed(
    repo: &Repo,
    folder: &Path,
    library: &snek_ffi::Library,
    source: &Path,
    current_version: &str,
) -> Result<bool> {
    let lock = folder.join(snek_ffi::lock::FILE);
    if !lock.is_file() {
        return Ok(false);
    }
    let relative_lock = lock
        .strip_prefix(&repo.root)
        .unwrap_or(&lock)
        .to_string_lossy()
        .replace('\\', "/");
    let changed = git(
        &repo.root,
        ["log", "-n", "1", "--format=%H", "--", &relative_lock],
    )?;
    let changed = changed.trim();
    if changed.is_empty() {
        return Ok(false);
    }
    let parent = git(&repo.root, ["rev-parse", &format!("{changed}^")])?;
    let parent = parent.trim();
    let old_lock = match git(&repo.root, ["show", &format!("{parent}:{relative_lock}")]) {
        Ok(it) => it,
        Err(_) => return Ok(false),
    };
    let old = Lock::read(&old_lock).map_err(|it| anyhow!(it))?;
    let breaks = old.breaks(&library.lock()).map_err(|it| anyhow!(it))?;
    if breaks.is_empty() {
        return Ok(false);
    }
    let relative_manifest = source
        .strip_prefix(&repo.root)
        .unwrap_or(source)
        .to_string_lossy()
        .replace('\\', "/");
    let old_manifest = git(
        &repo.root,
        ["show", &format!("{parent}:{relative_manifest}")],
    )?;
    let old_version = cargo_version_text(&old_manifest)?;
    ensure!(
        incompatible_version(&old_version, current_version),
        "breaking FFI changes require an incompatible package version bump from {old_version} to {current_version}:\n{}",
        breaks.join("\n")
    );
    Ok(true)
}

fn cargo_version_text(text: &str) -> Result<String> {
    let value: toml::Value = toml::from_str(text).context("parse Cargo.toml")?;
    value
        .get("package")
        .and_then(|it| it.get("version"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .context("Cargo.toml has no package.version")
}

fn incompatible_version(old: &str, new: &str) -> bool {
    let parse = |value: &str| {
        let mut parts = value
            .split('.')
            .map(|it| it.split('-').next().unwrap_or(it));
        Some((
            parts.next()?.parse::<u64>().ok()?,
            parts.next()?.parse::<u64>().ok()?,
            parts.next()?.parse::<u64>().ok()?,
        ))
    };
    let (Some(old), Some(new)) = (parse(old), parse(new)) else {
        return false;
    };
    if new <= old {
        return false;
    }
    if old.0 == 0 && old.1 == 0 {
        new != old
    } else if old.0 == 0 {
        new.1 > old.1
    } else {
        new.0 > old.0
    }
}

fn mir_inputs(
    repo: &Repo,
    manifest: &Manifest,
    library: &snek_ffi::Library,
    languages: &[Language],
) -> Result<Vec<(String, PathBuf)>> {
    let mut result = Vec::new();
    let mut add = |name: &str, folder: PathBuf| -> Result<()> {
        let path = folder.join("mir/rpkg.sha256");
        ensure!(path.is_file(), "{} has no committed MIR", folder.display());
        result.push((name.to_owned(), path));
        Ok(())
    };
    for name in &library.api.crates {
        let folder_name = manifest.folder(name)?;
        let folder = repo.folder(folder_name);
        add(name_of(folder_name), folder)?;
    }
    for language in languages {
        let suffix = match language {
            Language::C | Language::Cpp | Language::Go | Language::Swift => "c",
            Language::Python => "py",
            Language::Kotlin => "kt",
            Language::Node | Language::ReactNative => "node",
            Language::Web => continue,
        };
        let name = format!("{}_{}", library.name, suffix);
        let folder = repo.root.join(&repo.crates_dir).join(&name);
        if folder.is_dir() {
            add(&name, folder)?;
        }
    }
    result.sort_by(|left, right| left.0.cmp(&right.0));
    result.dedup_by(|left, right| left.0 == right.0);
    Ok(result)
}

fn resolve(repo: &Repo, manifest: &Manifest, program: &str) -> Result<PathBuf> {
    let several = repo.root.join(program);
    let is_library = several.join(snek_ffi::MANIFEST).exists();
    let folder = match (is_library, manifest.folder(program)) {
        (true, Ok(_)) => bail!("both a crate and a library are called {program}"),
        (true, Err(_)) => several,
        (false, it) => repo.folder(it?),
    };
    Ok(folder)
}

fn cargo_manifest(repo: &Repo, folder: &Path, name: &str) -> Result<PathBuf> {
    let candidates = [
        folder.join("Cargo.toml"),
        repo.root.join("generated").join(name).join("Cargo.toml"),
        repo.root
            .join("generated")
            .join(name.replace('-', "_"))
            .join("Cargo.toml"),
    ];
    candidates
        .iter()
        .find(|path| path.is_file())
        .cloned()
        .with_context(|| format!("no Cargo.toml for FFI package {name}"))
}

fn cargo_version(manifest: &Path) -> Result<String> {
    let text = fs::read_to_string(manifest).with_context(|| manifest.display().to_string())?;
    let value: toml::Value = toml::from_str(&text).context("parse Cargo.toml")?;
    value
        .get("package")
        .and_then(|it| it.get("version"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .context("Cargo.toml has no package.version")
}

fn root_rattle_commit(root: &Path) -> Result<String> {
    let text = fs::read_to_string(root.join("snek.toml"))?;
    let value: toml::Value = toml::from_str(&text).context("parse snek.toml")?;
    value
        .get("rattle")
        .and_then(|it| it.get("commit"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .context("snek.toml has no rattle.commit")
}

fn git<const N: usize>(root: &Path, args: [&str; N]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .context("start git")?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn language_name(language: Language) -> &'static str {
    match language {
        Language::C => "c",
        Language::Cpp => "cpp",
        Language::Go => "go",
        Language::Swift => "swift",
        Language::Python => "python",
        Language::Kotlin => "kotlin",
        Language::Node => "node",
        Language::ReactNative => "react-native",
        Language::Web => "web",
    }
}

fn build_native(repo: &Repo, name: &str, languages: &[Language], libraries: &Path) -> Result<()> {
    let executable = std::env::current_exe().context("find snek executable")?;
    for language in languages {
        let (suffix, extra, variants): (&str, &[&str], &[&str]) = match language {
            Language::C | Language::Cpp | Language::Go | Language::Swift => ("c", &[], &[""]),
            Language::Python => ("py", &["--python"], &["abi3", "abi3t"]),
            Language::Kotlin => ("kt", &[], &[""]),
            Language::Node => ("node", &["--node"], &[""]),
            Language::ReactNative => ("node", &["--react-native"], &[""]),
            Language::Web => continue,
        };
        let crate_name = format!("{name}_{suffix}");
        let generated_crate = repo.root.join(&repo.crates_dir).join(&crate_name);
        if !generated_crate.join("snek.toml").exists() {
            // A library can have a language binding generated without a committed MIR crate.
            // Packaging such a language would produce an artifact that has no proven native
            // implementation, so fail with the exact missing construct.
            bail!(
                "cannot pack {name} as {}: generated crate {} is missing; run `snek prove --write {crate_name}` first",
                language_name(*language),
                generated_crate.display()
            );
        }
        if !generated_crate.join("mir/rpkg.sha256").is_file() {
            bail!(
                "cannot pack {name} as {}: {} has no committed MIR",
                language_name(*language),
                generated_crate.display()
            );
        }
        for variant in variants {
            let out = libraries.join(language_name(*language)).join(variant);
            let mut command = Command::new("nix");
            command
                .arg("develop")
                .arg(".#llvm")
                .arg("--command")
                .arg(&executable)
                .arg("c")
                .arg(&crate_name)
                .arg("--out")
                .arg(&out)
                .args(extra)
                .current_dir(&repo.root);
            if matches!(language, Language::ReactNative) {
                command.arg("--name").arg(name);
            }
            if suffix == "py" {
                command.arg(variant);
            }
            let targets: &[&str] = if suffix == "node" {
                &[
                    "linux-x64",
                    "linux-arm64",
                    "mac-x64",
                    "mac-arm64",
                    "ios-arm64",
                    "ios-simulator-arm64",
                    "android-x64",
                    "android-arm64",
                ]
            } else {
                &[
                    "linux-x64",
                    "linux-arm64",
                    "mac-x64",
                    "mac-arm64",
                    "ios-arm64",
                    "ios-simulator-arm64",
                    "android-x64",
                    "android-arm64",
                    "windows-x64",
                    "windows-arm64",
                ]
            };
            if suffix == "node" {
                // Node-API addons are host modules. LLVM cannot make a Windows addon from the
                // portable N-API contract because Windows requires an explicit SDK export list.
                for target in targets {
                    command.arg("--target").arg(target);
                }
            } else {
                command.arg("--target").arg("all");
            }
            let result = command
                .output()
                .with_context(|| format!("build {crate_name} {variant}"))?;
            if !result.status.success() {
                return Err(anyhow!(
                    "native build for {} failed:\n{}{}",
                    language_name(*language),
                    String::from_utf8_lossy(&result.stdout),
                    String::from_utf8_lossy(&result.stderr)
                ));
            }
        }
    }
    Ok(())
}

fn build_web(crates: &[String], out: &Path) -> Result<()> {
    let executable = std::env::current_exe().context("find snek executable")?;
    let mut command = Command::new("nix");
    command
        .arg("shell")
        .arg("--inputs-from")
        .arg(".")
        .arg("nixpkgs#binaryen")
        .arg("--command")
        .arg(&executable)
        .arg("js")
        .args(crates)
        .arg("--out")
        .arg(out);
    let result = command.output().context("build web binding")?;
    if !result.status.success() {
        bail!(
            "web binding failed:\n{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    Ok(())
}

fn build_kotlin(bindings: &Path, libraries: &Path, root: &Path) -> Result<()> {
    fs::create_dir_all(libraries)?;
    let classes = libraries.join("classes.jar");
    let script = r#"
set -eu
fast="$3.fastnative.jar"
kotlinc "$1" -d "$fast"
coroutines="$(find /nix/store -maxdepth 1 -name 'kotlinx-coroutines-core-jvm-*.jar' -print -quit)"
kotlinc -classpath "$fast${coroutines:+:$coroutines}" "$2"/*.kt -d "$3"
rm -f "$fast"
"#;
    let result = Command::new("nix")
        .args([
            "develop",
            ".#kotlin",
            "--command",
            "bash",
            "-eu",
            "-c",
            script,
            "snek-kotlin",
        ])
        .arg(bindings.join("compileOnly/FastNative.kt"))
        .arg(bindings.join("kotlin"))
        .arg(&classes)
        .current_dir(root)
        .output()
        .context("compile Kotlin bindings")?;
    if !result.status.success() {
        bail!(
            "Kotlin compiler failed:\n{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    Ok(())
}

#[cfg(test)]
mod test {
    use super::language_name;
    use crate::ffi::Language;

    #[test]
    fn language_names_are_stable() {
        assert_eq!(language_name(Language::ReactNative), "react-native");
        assert_eq!(language_name(Language::Python), "python");
    }
}
