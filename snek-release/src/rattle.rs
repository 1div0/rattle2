//! Input-side release checks for crates whose public Rust is made from Rattle MIR.
//!
//! Rattle proves the MIR. This module only tests the recorded interface and the package plumbing
//! used by release tooling. It deliberately refuses a stale or unverifiable package instead of
//! falling back to the Rust-side checker.

use anyhow::{Context, Result, bail, ensure};
use rattle_ir::pkg::{self, Package};
use semver::Version;
use sha2::{Digest, Sha256};
use snek_semver::{self, Finding as InterfaceFinding};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use crate::api::{Finding, Source};
use crate::git;
use crate::workspace::{Crate, Workspace};

/// One crate's Rattle-side result.
#[derive(Default)]
pub struct Report {
    pub breaks: Vec<Finding>,
    pub additions: Vec<Finding>,
    pub notes: Vec<String>,
    /// Whether a current Rattle package was compared with a release baseline.
    pub checked: bool,
}

struct RattleCrate {
    source: PathBuf,
    exports: Vec<String>,
}

/// Check every changed Rattle package in `crates` against its crate tag.
pub fn check(
    workspace: &Workspace,
    crates: &[&Crate],
    published: &BTreeMap<String, Version>,
) -> Result<BTreeMap<String, Report>> {
    let root = git::toplevel(&workspace.root)?;
    let mir_url = root_manifest(&root)?
        .get("mir_url")
        .and_then(toml::Value::as_str)
        .map(str::to_owned);
    let cache = cache_dir()?;
    let mut reports = BTreeMap::new();
    for krate in crates {
        let mut report = Report::default();
        for rattle in discover(&krate.dir)? {
            let source = &rattle.source;
            let hash = committed(source, &root)?;
            let Some(version) = published.get(&krate.name) else {
                report.notes.push(format!(
                    "{}: no published Rattle baseline, so the interface diff is skipped",
                    source.display()
                ));
                continue;
            };
            let tag = format!("{}-v{version}", krate.name);
            let relative = source
                .strip_prefix(&root)
                .with_context(|| format!("{} is outside the repository", source.display()))?;
            let path = format!("{}/mir/rpkg.sha256", relative.display());
            let baseline_hash = match git::bytes(&root, &["show", &format!("{tag}:{path}")]) {
                Ok(bytes) => hash_line(&bytes).with_context(|| format!("reading {tag}:{path}"))?,
                Err(_) => {
                    report.notes.push(format!(
                        "{}: Rattle baseline tag {tag} has no {path}, so the interface diff is skipped",
                        krate.name
                    ));
                    continue;
                }
            };
            if baseline_hash == hash {
                continue;
            }
            let baseline_hash_bytes = git::bytes(&root, &["show", &format!("{tag}:{path}")])?;
            let baseline = match load_hash_file(&baseline_hash_bytes, &cache, mir_url.as_deref())? {
                Baseline::Missing => {
                    report.notes.push(format!(
                        "{}: Rattle baseline is missing, so the interface diff is skipped",
                        krate.name
                    ));
                    continue;
                }
                Baseline::OlderSchema { version } => {
                    report.notes.push(format!(
                        "{}: Rattle baseline uses older schema {version}, so the interface diff is skipped",
                        krate.name
                    ));
                    continue;
                }
                Baseline::Loaded(package) => *package,
            };
            let current = load(&hash, &cache, mir_url.as_deref())
                .with_context(|| format!("loading the current MIR package for {}", krate.name))?;
            let diff = snek_semver::diff_with_exports(&baseline, &current, Some(&rattle.exports));
            report.checked = true;
            report
                .breaks
                .extend(diff.breaks.into_iter().map(to_finding));
            report
                .additions
                .extend(diff.additions.into_iter().map(to_finding));
            report.notes.extend(diff.notes);
        }
        if !report.breaks.is_empty() || !report.additions.is_empty() || !report.notes.is_empty() {
            reports.insert(krate.name.clone(), report);
        }
    }
    Ok(reports)
}

/// Materialize Rattle-backed Cargo packages before `cargo package` or `cargo publish`.
///
/// Generated files are deliberately created only when absent. The returned guard removes files
/// it created when it goes out of scope, leaving a caller's checkout clean after a release step.
pub struct Materialized {
    created: Vec<PathBuf>,
}

impl Drop for Materialized {
    fn drop(&mut self) {
        for path in self.created.iter().rev() {
            let _ = fs::remove_dir_all(path);
        }
    }
}

pub fn materialize(workspace: &Workspace) -> Result<Materialized> {
    let root = git::toplevel(&workspace.root)?;
    let root_table = root_manifest(&root)?;
    let crates_dir = root_table
        .get("crates_dir")
        .and_then(toml::Value::as_str)
        .unwrap_or("rattle");
    let mut created = Vec::new();
    let mut materialized = BTreeSet::new();
    for krate in workspace.crates.iter().filter(|it| it.publish) {
        for rattle in discover(&krate.dir)? {
            let package = rattle
                .source
                .ancestors()
                .find(|it| it.join("Cargo.toml").is_file())
                .context("Rattle source has no enclosing Cargo package")?;
            let generated = package.join("src/generated");
            // Several nested Rattle programs can share one Cargo package. Generate that package
            // once, while retaining whether this operation created its output for cleanup.
            if !materialized.insert(generated.clone()) {
                continue;
            }
            let absent = !generated.exists();
            if absent {
                created.push(generated.clone());
            }
            let base = root.join(crates_dir);
            let relative = rattle
                .source
                .strip_prefix(&base)
                .or_else(|_| rattle.source.strip_prefix(&root))
                .context("Rattle source is outside the repository")?;
            let program = relative
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/");
            let executable = std::env::var_os("SNEK").unwrap_or_else(|| "snek".into());
            let status = Command::new(executable)
                .args(["rs", "materialize", &program])
                .current_dir(&root)
                .status()
                .with_context(|| format!("materializing Rattle crate {program}"))?;
            ensure!(
                status.success(),
                "snek rs materialize {program} failed: {status}"
            );
        }
    }
    Ok(Materialized { created })
}

fn to_finding(finding: InterfaceFinding) -> Finding {
    Finding {
        source: Source::RattleInterface,
        id: None,
        message: finding.reason,
        items: vec![finding.path],
    }
}

enum Baseline {
    Loaded(Box<Package>),
    Missing,
    OlderSchema { version: u32 },
}

fn discover(package: &Path) -> Result<Vec<RattleCrate>> {
    let mut manifests = Vec::new();
    if package.join("snek.toml").is_file() {
        manifests.push(package.to_path_buf());
    }
    let mut pending = vec![package.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in
            fs::read_dir(&folder).with_context(|| format!("reading {}", folder.display()))?
        {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                if !matches!(entry.file_name().to_str(), Some(".git" | "target" | ".tmp")) {
                    pending.push(path);
                }
            } else if entry.file_name() == "snek.toml" && path.parent() != Some(package) {
                manifests.push(path.parent().unwrap_or(package).to_path_buf());
            }
        }
    }
    manifests.sort();
    manifests.dedup();
    let mut found = Vec::new();
    for source in manifests {
        let text = fs::read_to_string(source.join("snek.toml"))?;
        let table: toml::Table = text.parse().with_context(|| source.display().to_string())?;
        if table.get("rs").is_none() || !source.join("mir/rpkg.sha256").is_file() {
            continue;
        }
        let _package = source
            .ancestors()
            .find(|it| it.join("Cargo.toml").is_file())
            .map(Path::to_path_buf)
            .with_context(|| {
                format!("{} has [rs] but no enclosing Cargo.toml", source.display())
            })?;
        let exports = table
            .get("rs")
            .and_then(|rs| rs.get("exports"))
            .and_then(toml::Value::as_array)
            .map(|all| {
                all.iter()
                    .filter_map(toml::Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        found.push(RattleCrate { source, exports });
    }
    Ok(found)
}

fn root_manifest(root: &Path) -> Result<toml::Table> {
    let path = root.join("snek.toml");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(toml::Table::new()),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    Ok(text.parse()?)
}

fn cache_dir() -> Result<PathBuf> {
    let root = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|it| it.join(".cache")))
        .context("neither HOME nor XDG_CACHE_HOME is set")?;
    let path = root.join("snek/mir");
    fs::create_dir_all(&path).with_context(|| format!("creating {}", path.display()))?;
    Ok(path)
}

fn hash_line(bytes: &[u8]) -> Result<String> {
    let text = std::str::from_utf8(bytes).context("rpkg.sha256 is not UTF-8")?;
    let hash = text
        .lines()
        .find_map(|line| line.split_once("  "))
        .and_then(|(hash, name)| (name == "rpkg.json" && hash.len() == 64).then_some(hash));
    hash.map(str::to_owned)
        .context("rpkg.sha256 has no valid hash of rpkg.json")
}

/// Verify the committed records before using a package. This catches a merge of MIR from one
/// proof with source records from another proof, which would otherwise make the semver result
/// meaningless.
fn committed(source: &Path, repository: &Path) -> Result<String> {
    let mir = source.join("mir");
    let hash_file = fs::read(mir.join("rpkg.sha256"))
        .with_context(|| format!("reading {}/mir/rpkg.sha256", source.display()))?;
    let text = std::str::from_utf8(&hash_file).context("rpkg.sha256 is not UTF-8")?;
    let mut expected = BTreeSet::new();
    for line in text.lines() {
        let (hash, name) = line
            .split_once("  ")
            .with_context(|| format!("invalid hash line {line:?}"))?;
        ensure!(valid_hash(hash), "invalid hash {hash}");
        let name = safe_relative(name).with_context(|| format!("invalid MIR path {name:?}"))?;
        let path = mir.join(name);
        let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let actual = hex(Sha256::digest(&bytes));
        ensure!(
            actual == hash,
            "{} has hash {actual}, expected {hash}",
            path.display()
        );
        expected.insert(name.to_string_lossy().into_owned());
    }
    let hash = hash_line(&hash_file)?;
    let sources = mir.join("sources.sha256");
    if sources.is_file() {
        let text = fs::read_to_string(&sources)?;
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let (hash, name) = line
                .split_once("  ")
                .with_context(|| format!("invalid sources.sha256 line {line:?}"))?;
            ensure!(valid_hash(hash), "invalid source hash {hash}");
            let name =
                safe_relative(name).with_context(|| format!("invalid source path {name:?}"))?;
            let local = source.join(name);
            let path = if local.is_file() {
                local
            } else {
                repository.join(name)
            };
            let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
            ensure!(
                hex(Sha256::digest(&bytes)) == hash,
                "{} is stale",
                path.display()
            );
        }
    }
    ensure!(
        expected.contains("sources.sha256") || !sources.is_file(),
        "rpkg.sha256 does not hash sources.sha256"
    );
    Ok(hash)
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn safe_relative(path: &str) -> Result<&Path> {
    let path = Path::new(path);
    ensure!(
        !path.is_absolute()
            && path
                .components()
                .all(|component| { matches!(component, Component::Normal(_)) }),
        "path must be relative and contain no parent components"
    );
    Ok(path)
}

fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn load(hash: &str, cache: &Path, mir_url: Option<&str>) -> Result<Package> {
    let path = cache.join(format!("{hash}.rpkg.zst"));
    if !path.is_file() {
        let base = mir_url
            .context("the MIR package is absent and mir_url is not configured")?
            .trim_end_matches('/');
        let url = format!("{base}/{hash}.rpkg.zst");
        let output = Command::new("curl")
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--proto",
                "=https",
                "--url",
                &url,
            ])
            .output()
            .with_context(|| format!("fetching {url}"))?;
        ensure!(
            output.status.success(),
            "fetching {url} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        fs::write(&path, output.stdout)?;
    }
    let packed = fs::read(&path)?;
    let mut decoder = zstd::Decoder::new(&packed[..]).context("MIR package is not zstd")?;
    let mut json = Vec::new();
    std::io::Read::read_to_end(&mut decoder, &mut json)?;
    ensure!(
        hex(Sha256::digest(&json)) == hash,
        "MIR package {hash} has the wrong SHA-256"
    );
    match load_bytes(&json)? {
        Baseline::Loaded(package) => Ok(*package),
        Baseline::OlderSchema { version } => bail!("MIR package uses older schema {version}"),
        Baseline::Missing => bail!("MIR package is missing"),
    }
}

fn load_hash_file(bytes: &[u8], cache: &Path, mir_url: Option<&str>) -> Result<Baseline> {
    let hash = hash_line(bytes)?;
    let path = cache.join(format!("{hash}.rpkg.zst"));
    if !path.is_file() {
        let Some(base) = mir_url else {
            return Ok(Baseline::Missing);
        };
        let url = format!("{}/{}.rpkg.zst", base.trim_end_matches('/'), hash);
        let output = Command::new("curl")
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--proto",
                "=https",
                "--url",
                &url,
            ])
            .output()?;
        if !output.status.success() {
            return Ok(Baseline::Missing);
        }
        fs::write(&path, output.stdout)?;
    }
    let packed = fs::read(&path)?;
    let mut decoder = zstd::Decoder::new(&packed[..])?;
    let mut json = Vec::new();
    std::io::Read::read_to_end(&mut decoder, &mut json)?;
    ensure!(
        hex(Sha256::digest(&json)) == hash,
        "baseline package {hash} has the wrong SHA-256"
    );
    load_bytes(&json)
}

fn load_bytes(bytes: &[u8]) -> Result<Baseline> {
    let value: serde_json::Value = serde_json::from_slice(bytes).context("parsing MIR package")?;
    let version = value
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        .context("MIR package has no schema_version")? as u32;
    if version < pkg::SCHEMA_VERSION {
        return Ok(Baseline::OlderSchema { version });
    }
    ensure!(
        version == pkg::SCHEMA_VERSION,
        "MIR package schema {version} is newer than {}",
        pkg::SCHEMA_VERSION
    );
    Ok(Baseline::Loaded(Box::new(
        Package::read(bytes).map_err(|error| anyhow::anyhow!(error))?,
    )))
}
