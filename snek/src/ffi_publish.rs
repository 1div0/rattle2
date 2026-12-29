//! Validated publication of archives produced by snek ffi pack.
use crate::baseline::{self, Baseline};
use crate::ffi::Language;

fn language_name(language: Language) -> &'static str {
    match language {
        Language::C => "c",
        Language::Cpp => "cpp",
        Language::Go => "go",
        Language::Swift => "swift",
        Language::Python => "python",
        Language::Kotlin => "kotlin",
        Language::Node => "node",
        Language::Web => "web",
    }
}
use crate::repo::Repo;
use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use flate2::read::GzDecoder;
use rattle_ir::pkg::Package;
use semver::Version;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use snek_ffi::lock::Lock;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;
use zip::ZipArchive;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
#[value(rename_all = "lowercase")]
pub(crate) enum Ceiling {
    Fix,
    Additive,
    Breaking,
}
impl Ceiling {
    fn allows(self, level: Level) -> bool {
        matches!(
            (self, level),
            (_, Level::None) | (Ceiling::Breaking, _) | (Ceiling::Additive, Level::Additive)
        )
    }
}
#[derive(Debug)]
pub(crate) struct Request<'a> {
    pub program: &'a str,
    pub languages: Vec<Language>,
    pub version: String,
    pub artifacts: Option<PathBuf>,
    pub baseline: Option<String>,
    pub first_release: bool,
    pub dry_run: bool,
    pub no_check: bool,
    pub max: Option<Ceiling>,
    pub swift_repo: Option<String>,
    pub go_repo: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    None,
    Additive,
    Breaking,
}
impl Level {
    fn name(self) -> &'static str {
        match self {
            Self::None => "fix",
            Self::Additive => "additive",
            Self::Breaking => "breaking",
        }
    }
}
#[derive(Debug, Deserialize)]
struct Metadata {
    schema: u32,
    name: String,
    cargo_name: String,
    version: String,
    source_commit: String,
    rattle_commit: String,
    mir: BTreeMap<String, String>,
    artifacts: Vec<String>,
}
#[derive(Debug, Deserialize)]
struct Attestation {
    source_commit: String,
    #[serde(rename = "crate")]
    glue: Option<String>,
    mir: Value,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    files: BTreeMap<String, String>,
}

pub(crate) fn run(request: Request<'_>) -> Result<()> {
    let repo = Repo::find()?;
    let manifest = repo.manifest()?;
    let (folder, library) = super::ffi::place(&repo, &manifest, request.program)?;
    let languages = languages(request.languages)?;
    let output = request.artifacts.unwrap_or_else(|| {
        repo.root
            .join(".tmp/ffi-pack")
            .join(request.program.replace('/', "_"))
            .join(&request.version)
    });
    let output = if output.is_absolute() {
        output
    } else {
        std::env::current_dir()?.join(output)
    };
    ensure!(
        output.is_dir(),
        "packed artifacts directory {} does not exist",
        output.display()
    );
    let metadata = metadata(&output)?;
    ensure!(
        metadata.schema == 1,
        "unsupported FFI package metadata schema {}",
        metadata.schema
    );
    ensure!(
        metadata.name == package_name(&folder, library)?,
        "packed package name does not match {}",
        request.program
    );
    ensure!(
        metadata.version == request.version,
        "packed version {} does not match --version {}",
        metadata.version,
        request.version
    );
    let commit = git(&repo.root, &["rev-parse", "HEAD"])?;
    ensure!(
        metadata.source_commit == commit,
        "packed artifacts came from {}, expected current commit {}",
        metadata.source_commit,
        commit
    );
    let root_manifest: toml::Table = fs::read_to_string(repo.root.join("snek.toml"))?.parse()?;
    let expected_rattle = root_manifest
        .get("rattle")
        .and_then(toml::Value::as_table)
        .and_then(|it| it.get("commit"))
        .and_then(toml::Value::as_str)
        .context("snek.toml [rattle].commit is missing")?;
    ensure!(
        metadata.rattle_commit == expected_rattle,
        "packed artifacts were proven by Rattle {}, expected {}",
        metadata.rattle_commit,
        expected_rattle
    );
    verify_mir(&repo, &metadata)?;
    let artifacts = verify_artifacts(&output, &metadata, &languages)?;
    let registry_prior = registry_has_prior(
        &metadata.name,
        &metadata.version,
        &languages,
        request.dry_run,
    )?;
    let base = discover_baseline(
        &repo.root,
        &metadata.name,
        &metadata.version,
        request.baseline.as_deref(),
        request.first_release,
    )?;
    ensure!(
        base.is_some() || !registry_prior,
        "a requested registry already has an earlier version, but no local source baseline is available"
    );
    let level = match base.as_deref() {
        Some(reference) => check_baseline(
            &repo,
            &folder,
            library,
            reference,
            languages.iter().any(|it| {
                matches!(
                    it,
                    Language::C | Language::Cpp | Language::Go | Language::Swift
                )
            }),
        )?,
        None => Level::None,
    };
    if let Some(ceiling) =
        active_ceiling(&repo.root, &metadata.name, request.max, request.no_check)?
    {
        ensure!(
            ceiling.allows(level),
            "FFI changes reach the {} phase, above the active ceiling {:?}",
            level.name(),
            ceiling
        );
    }
    if level == Level::Breaking
        && let Some(reference) = base.as_deref()
    {
        let old = baseline_version(&repo, reference, &folder, &metadata)?;
        let new = Version::parse(&metadata.version).context("--version is not valid semver")?;
        ensure!(
            incompatible(&old, &new),
            "breaking FFI changes require an incompatible version, but {old} -> {new} is compatible"
        );
    }
    check_destinations(
        &repo,
        &metadata.name,
        &languages,
        request.swift_repo.as_deref(),
        request.go_repo.as_deref(),
    )?;
    check_tools(&languages, request.dry_run)?;
    dispatch(
        &repo,
        &metadata,
        &artifacts,
        &languages,
        request.swift_repo.as_deref(),
        request.go_repo.as_deref(),
        request.dry_run,
    )?;
    if request.dry_run {
        println!("validated {} {} (dry run)", metadata.name, metadata.version);
        return Ok(());
    }
    source_tag(&repo.root, &metadata.name, &metadata.version, &commit)?;
    println!("published {} {}", metadata.name, metadata.version);
    Ok(())
}
fn languages(mut all: Vec<Language>) -> Result<Vec<Language>> {
    ensure!(!all.is_empty(), "snek ffi publish needs --lang");
    let mut seen = BTreeSet::new();
    all.retain(|it| seen.insert(language_name(*it)));
    Ok(all)
}
fn package_name(folder: &Path, library: bool) -> Result<String> {
    if library {
        let table: toml::Table = fs::read_to_string(folder.join("library.toml"))?.parse()?;
        return table
            .get("name")
            .and_then(toml::Value::as_str)
            .map(str::to_owned)
            .context("library.toml has no name");
    }
    Ok(rattle_lower::library::Library::read(folder)
        .map_err(anyhow::Error::msg)?
        .name)
}
fn metadata(root: &Path) -> Result<Metadata> {
    serde_json::from_str(
        &fs::read_to_string(root.join("metadata.json"))
            .context("packed artifacts have no metadata.json")?,
    )
    .context("parse packed metadata.json")
}
fn verify_mir(repo: &Repo, metadata: &Metadata) -> Result<()> {
    ensure!(
        !metadata.rattle_commit.is_empty(),
        "packed metadata has no Rattle commit"
    );
    for (name, expected) in &metadata.mir {
        let path = repo
            .root
            .join(&repo.crates_dir)
            .join(name)
            .join("mir/rpkg.sha256");
        ensure!(
            path.is_file(),
            "packed MIR input {name} is missing at {}",
            path.display()
        );
        ensure!(
            snek::Digest::of(&fs::read(&path)?).to_string() == *expected,
            "packed MIR input {name} differs from the current committed mir/rpkg.sha256"
        );
    }
    Ok(())
}
fn verify_artifacts(
    root: &Path,
    metadata: &Metadata,
    languages: &[Language],
) -> Result<BTreeMap<Language, Vec<PathBuf>>> {
    let mut result = BTreeMap::new();
    for &language in languages {
        let mut files = Vec::new();
        for name in &metadata.artifacts {
            if matches_artifact(language, name) {
                let path = root.join(name);
                ensure!(
                    path.is_file(),
                    "metadata names missing artifact {}",
                    path.display()
                );
                verify_artifact(
                    &path,
                    &metadata.name,
                    &metadata.version,
                    &metadata.source_commit,
                    &metadata.mir,
                )?;
                files.push(path);
            }
        }
        ensure!(
            !files.is_empty(),
            "packed artifacts contain no {} package",
            language_name(language)
        );
        result.insert(language, files);
    }
    Ok(result)
}
fn matches_artifact(language: Language, name: &str) -> bool {
    match language {
        Language::C => name.ends_with("-c.tar.gz"),
        Language::Cpp => name.ends_with("-cpp.tar.gz"),
        Language::Go => name.ends_with("-go.tar.gz"),
        Language::Swift => name.ends_with(".xcframework.zip"),
        Language::Python => {
            name.ends_with(".whl")
                || (name.ends_with(".tar.gz")
                    && !name.ends_with("-c.tar.gz")
                    && !name.ends_with("-cpp.tar.gz")
                    && !name.ends_with("-go.tar.gz"))
        }
        Language::Kotlin => name.ends_with("-android.aar") || name.ends_with("-maven.jar"),
        Language::Node => name.ends_with(".tgz") && !name.contains("-web-"),
        Language::Web => name.contains("-web-") && name.ends_with(".tgz"),
    }
}
fn verify_artifact(
    path: &Path,
    name: &str,
    version: &str,
    commit: &str,
    mir: &BTreeMap<String, String>,
) -> Result<()> {
    let mut attestations = Vec::new();
    let mut files = BTreeMap::new();
    if path.to_string_lossy().ends_with(".tar.gz") || path.to_string_lossy().ends_with(".tgz") {
        let mut archive = tar::Archive::new(GzDecoder::new(File::open(path)?));
        for entry in archive.entries()? {
            let mut entry = entry?;
            let file = entry.path()?.to_string_lossy().into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            if Path::new(&file)
                .file_name()
                .is_some_and(|it| it == "snek-ffi.json")
            {
                attestations.push(serde_json::from_slice::<Attestation>(&bytes)?);
            } else if entry.header().entry_type().is_file() {
                files.insert(file, bytes);
            }
        }
    } else {
        let mut archive = ZipArchive::new(File::open(path)?)?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index)?;
            let file = entry.name()?.into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            if Path::new(&file)
                .file_name()
                .is_some_and(|it| it == "snek-ffi.json")
            {
                attestations.push(serde_json::from_slice::<Attestation>(&bytes)?);
            } else if !entry.is_dir() {
                files.insert(file, bytes);
            }
        }
    }
    ensure!(
        !attestations.is_empty(),
        "{} has no snek-ffi.json attestation",
        path.display()
    );
    for attestation in attestations {
        if let Some(attested_name) = &attestation.name {
            ensure!(
                attested_name == name,
                "{} attests package {}, expected {name}",
                path.display(),
                attested_name
            );
        }
        if let Some(attested_version) = &attestation.version {
            ensure!(
                attested_version == version,
                "{} attests version {}, expected {version}",
                path.display(),
                attested_version
            );
        }
        ensure!(
            attestation.source_commit == commit,
            "{} was built from {}, expected {}",
            path.display(),
            attestation.source_commit,
            commit
        );
        for (file, expected) in &attestation.files {
            let bytes = files
                .get(file)
                .or_else(|| files.get(&format!("package/{file}")))
                .with_context(|| format!("{} attests missing file {file}", path.display()))?;
            ensure!(
                snek::Digest::of(bytes).to_string() == *expected,
                "{} attests {file} with the wrong bytes",
                path.display()
            );
        }
        ensure!(
            attestation.files.is_empty() || attestation.files.len() == files.len(),
            "{} has un-attested archive files",
            path.display()
        );
        match (attestation.glue, attestation.mir) {
            (Some(glue), Value::String(hash)) => ensure!(
                mir.get(&glue) == Some(&hash),
                "{} attests {} from the wrong MIR",
                path.display(),
                glue
            ),
            (None, Value::Object(values)) => {
                for (name, hash) in values {
                    ensure!(
                        mir.get(&name) == hash.as_str().map(str::to_owned).as_ref(),
                        "{} attests {} from the wrong MIR",
                        path.display(),
                        name
                    );
                }
            }
            _ => bail!(
                "{} has an invalid snek-ffi.json MIR attestation",
                path.display()
            ),
        }
    }
    Ok(())
}
fn registry_has_prior(
    name: &str,
    version: &str,
    languages: &[Language],
    dry: bool,
) -> Result<bool> {
    if dry {
        return Ok(false);
    }
    let requested = Version::parse(version).context("--version is not valid semver")?;
    let mut packages = Vec::new();
    if languages.contains(&Language::Node) {
        packages.push(name.to_ascii_lowercase());
    }
    if languages.contains(&Language::Web) {
        packages.push(format!("{}-web", name.to_ascii_lowercase()));
    }
    for package in packages {
        let output = Command::new("npm")
            .args(["view", &package, "versions", "--json"])
            .output()
            .with_context(|| format!("checking npm package {package}"))?;
        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr);
            ensure!(
                error.contains("404"),
                "npm registry check for {package} failed: {}",
                error.trim()
            );
            continue;
        }
        let versions: Value = serde_json::from_slice(&output.stdout)
            .with_context(|| format!("npm registry returned invalid versions for {package}"))?;
        let versions = versions
            .as_array()
            .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>())
            .or_else(|| versions.as_str().map(|it| vec![it]))
            .unwrap_or_default();
        if versions
            .into_iter()
            .filter_map(|it| Version::parse(it).ok())
            .any(|it| it < requested)
        {
            return Ok(true);
        }
    }
    Ok(false)
}
fn discover_baseline(
    root: &Path,
    name: &str,
    version: &str,
    explicit: Option<&str>,
    first: bool,
) -> Result<Option<String>> {
    if let Some(reference) = explicit {
        git(
            root,
            &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
        )?;
        return Ok(Some(reference.to_owned()));
    }
    let prefix = format!("{name}-ffi-v");
    let remote = git(root, &["ls-remote", "--tags", "origin"])?;
    let requested = Version::parse(version).context("--version is not valid semver")?;
    let mut prior: Option<Version> = None;
    let mut any_ffi_tag = false;
    for line in remote.lines() {
        let Some(tag) = line
            .split_once('\t')
            .and_then(|(_, value)| value.strip_prefix("refs/tags/"))
            .and_then(|it| it.strip_suffix("^{}"))
        else {
            continue;
        };
        let Some(raw) = tag.strip_prefix(&prefix) else {
            continue;
        };
        let candidate =
            Version::parse(raw).with_context(|| format!("remote tag {tag} is not valid semver"))?;
        if candidate < requested {
            any_ffi_tag = true;
        }
        if candidate < requested && prior.as_ref().is_none_or(|old| old < &candidate) {
            prior = Some(candidate);
        }
    }
    if let Some(version) = prior {
        ensure!(
            !first,
            "--first-release is only valid when no earlier FFI version exists on origin"
        );
        let tag = format!("{prefix}{version}");
        ensure!(
            git(
                root,
                &[
                    "rev-parse",
                    "--verify",
                    &format!("refs/tags/{tag}^{{commit}}")
                ]
            )
            .is_ok(),
            "remote baseline {tag} is not available locally. Fetch its tag before publishing"
        );
        return Ok(Some(tag));
    }
    ensure!(
        first || !any_ffi_tag,
        "origin has an FFI release tag but no usable baseline"
    );
    Ok(None)
}
fn active_ceiling(
    root: &Path,
    name: &str,
    max: Option<Ceiling>,
    no_check: bool,
) -> Result<Option<Ceiling>> {
    if no_check {
        return Ok(max);
    }
    let table: toml::Table = fs::read_to_string(root.join("snek.toml"))?.parse()?;
    let policy = table
        .get("release")
        .and_then(toml::Value::as_table)
        .and_then(|it| it.get("policy"));
    let configured = policy
        .and_then(|it| {
            it.as_table()
                .and_then(|table| {
                    table
                        .get(name)
                        .or_else(|| table.get("default"))
                        .and_then(toml::Value::as_str)
                })
                .or_else(|| it.as_str())
        })
        .map(parse_ceiling)
        .transpose()?;
    Ok(match (configured, max) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    })
}
fn parse_ceiling(value: &str) -> Result<Ceiling> {
    match value {
        "fix" => Ok(Ceiling::Fix),
        "additive" => Ok(Ceiling::Additive),
        "breaking" => Ok(Ceiling::Breaking),
        _ => bail!("release policy {value} is invalid"),
    }
}
fn check_baseline(
    repo: &Repo,
    folder: &Path,
    library: bool,
    reference: &str,
    c_required: bool,
) -> Result<Level> {
    let mut level = Level::None;
    let lock = folder.join(snek_ffi::lock::FILE);
    let old_lock = git(
        &repo.root,
        &[
            "show",
            &format!("{reference}:{}", relative(&repo.root, &lock)?),
        ],
    );
    ensure!(
        !c_required || lock.is_file(),
        "C-family publishing requires the current api.json lock"
    );
    ensure!(
        lock.is_file() || old_lock.is_err(),
        "baseline has api.json but current package has no api.json lock"
    );
    if lock.is_file() {
        let old = old_lock.with_context(|| format!("baseline {reference} has no api.json"))?;
        let old = Lock::read(&old).map_err(anyhow::Error::msg)?;
        let now = Lock::read(&fs::read_to_string(&lock)?).map_err(anyhow::Error::msg)?;
        let changes = old.changes(&now).map_err(anyhow::Error::msg)?;
        if !changes.breaks.is_empty() {
            level = Level::Breaking;
        } else if !changes.additions.is_empty() {
            level = Level::Additive;
        }
        for item in changes.breaks.iter().chain(&changes.additions) {
            println!("api: {item}");
        }
    }
    let names = if library {
        let table: toml::Table = fs::read_to_string(folder.join("library.toml"))?.parse()?;
        table
            .get("crates")
            .and_then(toml::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|it| it.get("crate").and_then(toml::Value::as_str))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    } else {
        vec![
            rattle_lower::library::Library::read(folder)
                .map_err(anyhow::Error::msg)?
                .name,
        ]
    };
    let root_table: toml::Table = fs::read_to_string(repo.root.join("snek.toml"))?.parse()?;
    let url = root_table.get("mir_url").and_then(toml::Value::as_str);
    let cache = cache_dir()?;
    for name in names {
        let path = repo.root.join(&repo.crates_dir).join(&name);
        let old = match baseline::load(
            reference,
            Path::new(&format!("{}/{}", repo.crates_dir, name)),
            &cache,
            url,
        )? {
            Baseline::Loaded(package) => package,
            Baseline::OlderSchema { version } => {
                println!("{name}: baseline MIR schema {version} is older");
                continue;
            }
            Baseline::Missing => bail!("baseline {reference} has no MIR package for {name}"),
        };
        let now = load_current(&path, &cache, url)?;
        let old_exports = exports_at(&repo.root, reference, &path)?;
        let now_exports = exports_now(&path)?;
        let report =
            snek_semver::diff_with_export_lists(&old, &now, &old_exports, &now_exports, &[], &[]);
        if !report.breaks.is_empty() {
            level = Level::Breaking;
        } else if level < Level::Additive && !report.additions.is_empty() {
            level = Level::Additive;
        }
        for item in report.breaks.iter().chain(&report.additions) {
            println!("MIR: {item}");
        }
    }
    Ok(level)
}
fn baseline_version(
    repo: &Repo,
    reference: &str,
    folder: &Path,
    metadata: &Metadata,
) -> Result<Version> {
    let candidates = [
        folder.join("Cargo.toml"),
        repo.root
            .join("generated")
            .join(&metadata.cargo_name)
            .join("Cargo.toml"),
        repo.root
            .join("generated")
            .join(metadata.cargo_name.replace('-', "_"))
            .join("Cargo.toml"),
    ];
    for path in candidates {
        let Ok(relative) = relative(&repo.root, &path) else {
            continue;
        };
        let Ok(text) = git(&repo.root, &["show", &format!("{reference}:{relative}")]) else {
            continue;
        };
        let table: toml::Table = text.parse()?;
        if let Some(version) = table
            .get("package")
            .and_then(|it| it.get("version"))
            .and_then(toml::Value::as_str)
        {
            return Version::parse(version).context("baseline version is invalid");
        }
    }
    bail!(
        "baseline {reference} has no Cargo.toml for {}",
        metadata.cargo_name
    )
}

fn exports_now(path: &Path) -> Result<Vec<String>> {
    let file = if path.join("library.toml").is_file() {
        "library.toml"
    } else {
        "snek.toml"
    };
    Ok(exports_table(
        &fs::read_to_string(path.join(file))?.parse()?,
    ))
}
fn exports_at(root: &Path, reference: &str, path: &Path) -> Result<Vec<String>> {
    let file = if path.join("library.toml").is_file() {
        "library.toml"
    } else {
        "snek.toml"
    };
    Ok(exports_table(
        &git(
            root,
            &[
                "show",
                &format!("{reference}:{}", relative(root, &path.join(file))?),
            ],
        )?
        .parse()?,
    ))
}
fn exports_table(table: &toml::Table) -> Vec<String> {
    let mut exports: Vec<String> = table
        .get("rs")
        .and_then(|it| it.get("exports"))
        .and_then(toml::Value::as_array)
        .map(|all| {
            all.iter()
                .filter_map(toml::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if exports.is_empty() {
        exports = table
            .get("crates")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .flat_map(|crate_table| {
                crate_table
                    .get("exports")
                    .and_then(toml::Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(toml::Value::as_str)
                    .map(str::to_owned)
            })
            .collect();
    }
    exports
}
fn cache_dir() -> Result<PathBuf> {
    let root = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(std::env::home_dir)
        .context("no cache directory")?;
    let path = root.join("snek/mir");
    fs::create_dir_all(&path)?;
    Ok(path)
}
fn load_current(path: &Path, cache: &Path, url: Option<&str>) -> Result<Package> {
    let hash = hash_line(&fs::read(path.join("mir/rpkg.sha256"))?)?;
    let archive = cache.join(format!("{hash}.rpkg.zst"));
    if !archive.is_file() {
        let base = url
            .context("current MIR package is absent and mir_url is not configured")?
            .trim_end_matches('/');
        let output = Command::new("curl")
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--proto",
                "=https",
                "--url",
                &format!("{base}/{hash}.rpkg.zst"),
            ])
            .output()?;
        ensure!(
            output.status.success(),
            "fetching current MIR package failed"
        );
        fs::write(&archive, output.stdout)?;
    }
    let bytes = fs::read(archive)?;
    let mut decoder = zstd::Decoder::new(&bytes[..])?;
    let mut json = Vec::new();
    decoder.read_to_end(&mut json)?;
    ensure!(
        hex(Sha256::digest(&json)) == hash,
        "current MIR package has the wrong SHA-256"
    );
    Package::read(&json).map_err(|error| anyhow::anyhow!(error))
}
fn hash_line(bytes: &[u8]) -> Result<String> {
    let text = std::str::from_utf8(bytes)?;
    text.lines()
        .find_map(|line| line.split_once("  "))
        .and_then(|(hash, file)| {
            (file == "rpkg.json" && hash.len() == 64).then_some(hash.to_owned())
        })
        .context("mir/rpkg.sha256 has no rpkg.json hash")
}
fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn check_destinations(
    repo: &Repo,
    name: &str,
    languages: &[Language],
    swift: Option<&str>,
    go: Option<&str>,
) -> Result<()> {
    let table: toml::Table = fs::read_to_string(repo.root.join("snek.toml"))?.parse()?;
    let config = table
        .get("release")
        .and_then(toml::Value::as_table)
        .and_then(|it| it.get("ffi"))
        .and_then(toml::Value::as_table)
        .and_then(|it| it.get(name))
        .and_then(toml::Value::as_table);
    let configured = |key| {
        config
            .and_then(|it| it.get(key))
            .and_then(toml::Value::as_str)
    };
    if languages.contains(&Language::Swift) {
        ensure!(
            swift.or_else(|| configured("swift_repo")).is_some(),
            "Swift publishing needs a destination repository"
        );
    }
    if languages.contains(&Language::Go) {
        ensure!(
            go.or_else(|| configured("go_repo")).is_some(),
            "Go publishing needs a destination repository"
        );
    }
    Ok(())
}
fn check_tools(languages: &[Language], dry: bool) -> Result<()> {
    if dry {
        return Ok(());
    }
    let mut required = BTreeSet::from(["git"]);
    for language in languages {
        match language {
            Language::Node | Language::Web => {
                required.insert("npm");
            }
            Language::Python => ensure!(
                command_exists("uv") || command_exists("twine"),
                "Python publishing requires uv or twine on PATH"
            ),
            Language::Kotlin => {
                required.insert("mvn");
            }
            Language::C | Language::Cpp | Language::Swift => {
                required.insert("gh");
            }
            Language::Go => {}
        }
    }
    for tool in required {
        ensure!(
            command_exists(tool),
            "required publishing CLI {tool} is unavailable"
        );
    }
    Ok(())
}
fn dispatch(
    repo: &Repo,
    metadata: &Metadata,
    artifacts: &BTreeMap<Language, Vec<PathBuf>>,
    languages: &[Language],
    swift: Option<&str>,
    go: Option<&str>,
    dry: bool,
) -> Result<()> {
    for &language in languages {
        let files = &artifacts[&language];
        match language {
            Language::Node | Language::Web => {
                for file in files {
                    npm(file, dry)?
                }
            }
            Language::Python => python(files, dry)?,
            Language::Kotlin => maven(repo, metadata, files, dry)?,
            Language::C | Language::Cpp => github_release(repo, metadata, files, dry)?,
            Language::Swift => {
                github_release(repo, metadata, files, dry)?;
                destination(
                    repo,
                    metadata,
                    files,
                    swift.context("Swift destination missing")?,
                    false,
                    dry,
                )?;
            }
            Language::Go => destination(
                repo,
                metadata,
                files,
                go.context("Go destination missing")?,
                true,
                dry,
            )?,
        }
    }
    Ok(())
}
fn npm(file: &Path, dry: bool) -> Result<()> {
    if !dry {
        let (package, version) = npm_identity(file)?;
        if npm_versions(&package)?.iter().any(|it| it == &version) {
            println!("skipping already-published npm package {package}@{version}");
            return Ok(());
        }
    }
    let mut args = vec!["publish".into(), file.display().to_string()];
    if dry {
        args.push("--dry-run".into());
    } else {
        args.push("--provenance".into());
    }
    run_required("npm", &args, None)
}
fn npm_identity(file: &Path) -> Result<(String, String)> {
    let mut archive = tar::Archive::new(GzDecoder::new(File::open(file)?));
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.path()?.to_string_lossy() == "package/package.json" {
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            let value: Value = serde_json::from_slice(&bytes)?;
            let name = value
                .get("name")
                .and_then(Value::as_str)
                .context("npm package.json has no name")?;
            let version = value
                .get("version")
                .and_then(Value::as_str)
                .context("npm package.json has no version")?;
            return Ok((name.to_owned(), version.to_owned()));
        }
    }
    bail!("{} has no package/package.json", file.display())
}

fn npm_versions(package: &str) -> Result<Vec<String>> {
    let output = Command::new("npm")
        .args(["view", package, "versions", "--json"])
        .output()
        .with_context(|| format!("checking npm package {package}"))?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        ensure!(
            error.contains("404"),
            "npm registry check for {package} failed: {}",
            error.trim()
        );
        return Ok(Vec::new());
    }
    let versions: Value = serde_json::from_slice(&output.stdout)
        .with_context(|| format!("npm registry returned invalid versions for {package}"))?;
    Ok(versions
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default())
}
fn python(files: &[PathBuf], dry: bool) -> Result<()> {
    let program = if command_exists("uv") { "uv" } else { "twine" };
    if dry && program == "twine" {
        let mut check = vec!["check".into()];
        check.extend(files.iter().map(|it| it.display().to_string()));
        run_required(program, &check, None)?;
        return Ok(());
    }
    let mut args = if program == "uv" {
        vec!["publish".into()]
    } else {
        vec!["upload".into()]
    };
    if dry && program == "uv" {
        args.push("--dry-run".into());
    }
    args.extend(files.iter().map(|it| it.display().to_string()));
    run_required(program, &args, None)
}
fn maven(repo: &Repo, metadata: &Metadata, files: &[PathBuf], dry: bool) -> Result<()> {
    let table: toml::Table = fs::read_to_string(repo.root.join("snek.toml"))?.parse()?;
    let group = table
        .get("release")
        .and_then(toml::Value::as_table)
        .and_then(|it| it.get("ffi"))
        .and_then(toml::Value::as_table)
        .and_then(|it| it.get(&metadata.name))
        .and_then(toml::Value::as_table)
        .and_then(|it| it.get("maven_group"))
        .and_then(toml::Value::as_str)
        .unwrap_or("ai.kixel");
    for file in files {
        if dry {
            println!(
                "maven validate {group}:{} {}",
                metadata.name,
                file.display()
            );
        } else {
            run_required(
                "mvn",
                &[
                    "deploy:deploy-file".into(),
                    format!("-Dfile={}", file.display()),
                    format!("-DartifactId={}", metadata.name),
                    format!("-Dversion={}", metadata.version),
                    format!("-DgroupId={group}"),
                    "-DrepositoryId=central".into(),
                ],
                None,
            )?;
        }
    }
    Ok(())
}
fn github_release(repo: &Repo, metadata: &Metadata, files: &[PathBuf], dry: bool) -> Result<()> {
    let tag = format!("{}-ffi-v{}", metadata.name, metadata.version);
    if dry {
        println!("gh release upload {tag}");
        return Ok(());
    }
    let status = Command::new("gh")
        .args(["release", "view", &tag])
        .current_dir(&repo.root)
        .status()?;
    let action = if status.success() { "upload" } else { "create" };
    let mut args = vec!["release".into(), action.into(), tag];
    args.extend(files.iter().map(|it| it.display().to_string()));
    if action == "upload" {
        args.push("--clobber".into());
    }
    run_required("gh", &args, Some(&repo.root))
}
fn destination(
    repo: &Repo,
    metadata: &Metadata,
    files: &[PathBuf],
    remote: &str,
    go: bool,
    dry: bool,
) -> Result<()> {
    let temp = TempDir::new()?;
    if dry {
        println!("git push {remote}");
        return Ok(());
    }
    let tag = if go {
        format!("v{}", metadata.version)
    } else {
        metadata.version.clone()
    };
    let tag_ref = format!("refs/tags/{tag}");
    let existing = Command::new("git")
        .args(["ls-remote", "--tags", remote, &tag_ref])
        .current_dir(&repo.root)
        .output()
        .with_context(|| format!("checking destination repository {remote}"))?;
    ensure!(
        existing.status.success(),
        "checking destination repository {remote} failed: {}",
        String::from_utf8_lossy(&existing.stderr).trim()
    );
    if !String::from_utf8(existing.stdout)?.trim().is_empty() {
        println!("skipping already-published destination tag {tag} at {remote}");
        return Ok(());
    }
    let clone = temp.path().join("repo");
    run_required(
        "git",
        &["clone".into(), remote.into(), clone.display().to_string()],
        None,
    )?;
    let archive = files.first().context("destination has no artifact")?;
    if go {
        let unpack = temp.path().join("unpack");
        fs::create_dir_all(&unpack)?;
        tar::Archive::new(GzDecoder::new(File::open(archive)?)).unpack(&unpack)?;
        copy_tree(&unpack, &clone)?;
    } else {
        ZipArchive::new(File::open(archive)?)?.extract(&clone)?;
        let package = clone.join("Package.swift");
        let text = fs::read_to_string(&package).context("Swift package has no Package.swift")?;
        let repository = repo
            .manifest()?
            .root()
            .repository
            .clone()
            .context("Swift publishing needs repository in snek.toml")?;
        let tag = format!("{}-ffi-v{}", metadata.name, metadata.version);
        let url = format!(
            "https://github.com/{repository}/releases/download/{tag}/{}",
            archive
                .file_name()
                .and_then(|it| it.to_str())
                .context("Swift archive name is not UTF-8")?
        );
        let checksum = hex(Sha256::digest(&fs::read(archive)?));
        let old = format!(
            ".binaryTarget(name: \"C_{}\", path: \"{}.xcframework\")",
            metadata.name, metadata.name
        );
        let new = format!(
            ".binaryTarget(name: \"C_{}\", url: \"{url}\", checksum: \"{checksum}\")",
            metadata.name
        );
        ensure!(
            text.contains(&old),
            "Swift Package.swift has no local binary target to publish"
        );
        fs::write(package, text.replace(&old, &new))?;
    }
    run_required(
        "git",
        &[
            "-C".into(),
            clone.display().to_string(),
            "add".into(),
            ".".into(),
        ],
        None,
    )?;
    run_required(
        "git",
        &[
            "-C".into(),
            clone.display().to_string(),
            "-c".into(),
            "user.name=snek".into(),
            "-c".into(),
            "user.email=snek@localhost".into(),
            "commit".into(),
            "-m".into(),
            format!("Release {}", metadata.version),
        ],
        None,
    )?;
    run_required(
        "git",
        &["-C".into(), clone.display().to_string(), "tag".into(), tag],
        None,
    )?;
    run_required(
        "git",
        &[
            "-C".into(),
            clone.display().to_string(),
            "push".into(),
            "--tags".into(),
            "origin".into(),
        ],
        None,
    )
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            fs::create_dir_all(&dest)?;
            copy_tree(&entry.path(), &dest)?;
        } else {
            fs::copy(entry.path(), dest)?;
        }
    }
    Ok(())
}
fn source_tag(root: &Path, name: &str, version: &str, commit: &str) -> Result<()> {
    let tag = format!("{name}-ffi-v{version}");
    if let Ok(existing) = git(
        root,
        &[
            "rev-parse",
            "--verify",
            &format!("refs/tags/{tag}^{{commit}}"),
        ],
    ) {
        ensure!(
            existing == commit,
            "tag {tag} already points to {existing}, expected {commit}"
        );
        return Ok(());
    }
    let remote = git(
        root,
        &[
            "ls-remote",
            "--tags",
            "origin",
            &tag,
            &format!("{tag}^{{}}"),
        ],
    )?;
    if let Some(existing) = remote.lines().find_map(|line| {
        line.split_once('\t').and_then(|(sha, reference)| {
            (reference == format!("refs/tags/{tag}")
                || reference == format!("refs/tags/{tag}^{{}}"))
            .then_some(sha)
        })
    }) {
        ensure!(
            existing == commit,
            "remote tag {tag} already points to {existing}, expected {commit}"
        );
        return Ok(());
    }
    run_required(
        "git",
        &[
            "push".into(),
            "origin".into(),
            format!("{commit}:refs/tags/{tag}"),
        ],
        Some(root),
    )
}
fn incompatible(old: &Version, new: &Version) -> bool {
    let series = |v: &Version| match (v.major, v.minor) {
        (0, 0) => (0, 0, v.patch),
        (0, minor) => (0, minor, 0),
        (major, _) => (major, 0, 0),
    };
    new > old && series(new) != series(old)
}
fn relative(root: &Path, path: &Path) -> Result<String> {
    Ok(path
        .strip_prefix(root)?
        .to_string_lossy()
        .replace('\\', "/"))
}
fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git").args(args).current_dir(root).output()?;
    ensure!(
        output.status.success(),
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}
fn command_exists(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|value| std::env::split_paths(&value).any(|path| path.join(name).is_file()))
        .unwrap_or(false)
}
fn run_required(program: &str, args: &[String], cwd: Option<&Path>) -> Result<()> {
    let mut command = Command::new(program);
    command.args(args);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let status = command
        .status()
        .with_context(|| format!("required publishing CLI {program} is unavailable"))?;
    ensure!(status.success(), "{program} failed with {status}");
    Ok(())
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn artifact_suffixes_are_disjoint() {
        assert!(matches_artifact(Language::C, "demo-1.0.0-c.tar.gz"));
        assert!(matches_artifact(
            Language::Python,
            "demo-1.0.0-cp311-abi3-linux.whl"
        ));
        assert!(matches_artifact(Language::Web, "demo-web-1.0.0.tgz"));
        assert!(!matches_artifact(Language::Node, "demo-web-1.0.0.tgz"));
    }

    #[test]
    fn semver_series_matches_registry_rules() {
        let v = |value: &str| Version::parse(value).unwrap();
        assert!(!incompatible(&v("0.2.1"), &v("0.2.2")));
        assert!(incompatible(&v("0.2.1"), &v("0.3.0")));
        assert!(incompatible(&v("1.2.1"), &v("2.0.0")));
    }

    #[test]
    fn ceilings_tighten() {
        assert!(Ceiling::Fix.allows(Level::None));
        assert!(!Ceiling::Fix.allows(Level::Additive));
        assert!(Ceiling::Additive.allows(Level::Additive));
        assert!(!Ceiling::Additive.allows(Level::Breaking));
    }
}
