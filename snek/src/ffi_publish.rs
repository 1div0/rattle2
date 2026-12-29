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
use base64::Engine as _;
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
    pub maven_group: Option<String>,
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
    name: String,
    version: String,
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
    let expected_rattle = manifest.root().rattle.commit.as_str();
    ensure!(
        metadata.rattle_commit == expected_rattle,
        "packed artifacts were proven by Rattle {}, expected {}",
        metadata.rattle_commit,
        expected_rattle
    );
    let source = rattle_lower::library::Library::read(&folder).map_err(anyhow::Error::msg)?;
    let fresh: Vec<String> = source
        .crates
        .iter()
        .filter_map(|name| manifest.folder(name).ok().map(str::to_owned))
        .collect();
    crate::ensure_fresh(&repo, &manifest, fresh.iter())?;
    verify_mir(&repo, &manifest, &metadata)?;
    let artifacts = verify_artifacts(&output, &metadata, &languages)?;
    let (swift_repo, go_repo) = check_destinations(
        &repo,
        &metadata.name,
        &languages,
        request.swift_repo.as_deref(),
        request.go_repo.as_deref(),
    )?;
    let registry_prior = registry_has_prior(
        &metadata.name,
        &metadata.version,
        &languages,
        request.dry_run,
        swift_repo.as_deref(),
        go_repo.as_deref(),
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
    if let Some(ceiling) = active_ceiling(
        &repo.root,
        &metadata.name,
        Some(&metadata.cargo_name),
        request.max,
        request.no_check,
    )? {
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
    check_tools(&languages, request.dry_run)?;
    let release_needs_tag = languages
        .iter()
        .any(|it| matches!(it, Language::C | Language::Cpp | Language::Swift));
    if !request.dry_run && release_needs_tag {
        source_tag(&repo.root, &metadata.name, &metadata.version, &commit)?;
    }
    dispatch(
        &repo,
        &metadata,
        &artifacts,
        &languages,
        swift_repo.as_deref(),
        go_repo.as_deref(),
        request.maven_group.as_deref(),
        &commit,
        request.dry_run,
    )?;
    if !request.dry_run {
        source_tag(&repo.root, &metadata.name, &metadata.version, &commit)?;
    }
    if request.dry_run {
        println!("validated {} {} (dry run)", metadata.name, metadata.version);
        return Ok(());
    }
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
fn verify_mir(repo: &Repo, manifest: &snek::manifest::Manifest, metadata: &Metadata) -> Result<()> {
    ensure!(
        !metadata.rattle_commit.is_empty(),
        "packed metadata has no Rattle commit"
    );
    for (name, expected) in &metadata.mir {
        let path = manifest
            .folder(name)
            .map(|folder| repo.folder(folder))
            .unwrap_or_else(|_| repo.folder(name))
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
            validate_archive_path(&file, path)?;
            if Path::new(&file)
                .file_name()
                .is_some_and(|it| it == "snek-ffi.json")
            {
                attestations.push(serde_json::from_slice::<Attestation>(&bytes)?);
            } else if entry.header().entry_type().is_file() {
                files.insert(file.to_string(), bytes);
            } else {
                bail!("{} contains unsupported tar entry {file}", path.display());
            }
        }
    } else {
        let mut archive = ZipArchive::new(File::open(path)?)?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index)?;
            let file = entry.name()?.to_string();
            validate_archive_path(&file, path)?;
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            if Path::new(&file)
                .file_name()
                .is_some_and(|it| it == "snek-ffi.json")
            {
                attestations.push(serde_json::from_slice::<Attestation>(&bytes)?);
            } else if !entry.is_dir() {
                ensure!(
                    entry.is_file(),
                    "{} contains unsupported zip entry {file}",
                    path.display()
                );
                files.insert(file.to_string(), bytes);
            }
        }
    }
    ensure!(
        !attestations.is_empty(),
        "{} has no snek-ffi.json attestation",
        path.display()
    );
    for attestation in attestations {
        ensure!(
            attestation.name == name,
            "{} attests package {}, expected {name}",
            path.display(),
            attestation.name
        );
        ensure!(
            attestation.version == version,
            "{} attests version {}, expected {version}",
            path.display(),
            attestation.version
        );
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
        if attestation.files.len() != files.len() {
            ensure!(
                attestation
                    .files
                    .len()
                    .checked_add(1)
                    .is_some_and(|count| files.len() == count)
                    && files
                        .keys()
                        .any(|file| Path::new(file).file_name().is_some_and(|it| it == "RECORD")),
                "{} has un-attested archive files",
                path.display()
            );
            verify_record(&files, &attestation.files, path)?;
        }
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

fn validate_archive_path(file: &str, archive: &Path) -> Result<()> {
    let path = Path::new(file);
    ensure!(
        !path.is_absolute()
            && path
                .components()
                .all(|component| { matches!(component, std::path::Component::Normal(_)) }),
        "{} contains unsafe archive path {file}",
        archive.display()
    );
    ensure!(
        !path.components().any(|component| {
            matches!(component, std::path::Component::Normal(value) if value == ".git")
        }),
        "{} contains Git metadata path {file}",
        archive.display()
    );
    Ok(())
}

fn verify_record(
    files: &BTreeMap<String, Vec<u8>>,
    attested: &BTreeMap<String, String>,
    archive: &Path,
) -> Result<()> {
    let record_name = files
        .keys()
        .find(|file| Path::new(file).file_name().is_some_and(|it| it == "RECORD"))
        .context("wheel has no RECORD")?;
    let text = std::str::from_utf8(&files[record_name])?;
    let mut found = BTreeSet::new();
    for line in text.lines() {
        let (file, rest) = line
            .split_once(',')
            .with_context(|| format!("{} has malformed RECORD entry", archive.display()))?;
        if file == record_name {
            ensure!(
                rest == ",",
                "{} has a hashed RECORD entry",
                archive.display()
            );
            continue;
        }
        let (hash, size) = rest
            .split_once(',')
            .with_context(|| format!("{} has malformed RECORD entry", archive.display()))?;
        let expected = attested
            .get(file)
            .or_else(|| attested.get(file.strip_prefix("package/").unwrap_or(file)))
            .with_context(|| format!("{} RECORD names unattested {file}", archive.display()))?;
        let bytes = files
            .get(file)
            .with_context(|| format!("{} RECORD names missing {file}", archive.display()))?;
        let digest = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(snek::Digest::of(bytes).as_bytes());
        ensure!(
            format!("sha256={digest}") == hash,
            "{} RECORD hashes {file} incorrectly",
            archive.display()
        );
        ensure!(
            size.parse::<usize>()? == bytes.len(),
            "{} RECORD sizes {file} incorrectly",
            archive.display()
        );
        ensure!(
            expected == &snek::Digest::of(bytes).to_string(),
            "{} RECORD disagrees with attestation for {file}",
            archive.display()
        );
        found.insert(file.to_owned());
    }
    ensure!(
        found.len() == attested.len(),
        "{} RECORD omits attested files",
        archive.display()
    );
    Ok(())
}
fn registry_has_prior(
    name: &str,
    version: &str,
    languages: &[Language],
    _dry: bool,
    swift_repo: Option<&str>,
    go_repo: Option<&str>,
) -> Result<bool> {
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
    if languages.contains(&Language::Python) {
        let package = name.replace('_', "-").to_ascii_lowercase();
        let url = format!("https://pypi.org/pypi/{package}/json");
        let output = Command::new("curl")
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--proto",
                "=https",
                &url,
            ])
            .output()
            .with_context(|| format!("checking PyPI package {package}"))?;
        if output.status.success() {
            let value: Value = serde_json::from_slice(&output.stdout)
                .with_context(|| format!("PyPI returned invalid metadata for {package}"))?;
            if value
                .get("releases")
                .and_then(Value::as_object)
                .is_some_and(|releases| {
                    releases
                        .keys()
                        .filter_map(|it| Version::parse(it).ok())
                        .any(|it| it < requested)
                })
            {
                return Ok(true);
            }
        } else if !String::from_utf8_lossy(&output.stderr).contains("404") {
            bail!(
                "PyPI registry check for {package} failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
    }
    for (language, remote, prefix) in [
        (Language::Swift, swift_repo, ""),
        (Language::Go, go_repo, "v"),
    ] {
        if languages.contains(&language)
            && let Some(remote) = remote
        {
            let output = Command::new("git")
                .args(["ls-remote", "--tags", remote])
                .output()
                .with_context(|| format!("checking destination repository {remote}"))?;
            ensure!(
                output.status.success(),
                "checking destination repository {remote} failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
            for line in String::from_utf8(output.stdout)?.lines() {
                let Some((_, reference)) = line.split_once('\t') else {
                    continue;
                };
                let Some(tag) = reference
                    .strip_prefix("refs/tags/")
                    .and_then(|it| it.strip_suffix("^{}"))
                else {
                    continue;
                };
                let tag = tag.strip_prefix(prefix).unwrap_or(tag);
                if Version::parse(tag)
                    .ok()
                    .is_some_and(|candidate| candidate < requested)
                {
                    return Ok(true);
                }
            }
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
    let mut tags = BTreeMap::<String, String>::new();
    for line in remote.lines() {
        let Some((sha, reference)) = line.split_once('\t') else {
            continue;
        };
        let Some(tag) = reference.strip_prefix("refs/tags/") else {
            continue;
        };
        if let Some(tag) = tag.strip_suffix("^{}") {
            tags.insert(tag.to_owned(), sha.to_owned());
        } else {
            tags.entry(tag.to_owned()).or_insert_with(|| sha.to_owned());
        }
    }
    for tag in tags.keys() {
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
                &["cat-file", "-e", &format!("refs/tags/{tag}^{{commit}}")]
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
    cargo_name: Option<&str>,
    max: Option<Ceiling>,
    no_check: bool,
) -> Result<Option<Ceiling>> {
    if no_check {
        return Ok(max);
    }
    let table: toml::Table = fs::read_to_string(root.join("snek.toml"))?.parse()?;
    let release = table.get("release").and_then(toml::Value::as_table);
    let policy = release
        .and_then(|it| it.get("policy"))
        .and_then(toml::Value::as_table);
    let groups = release
        .and_then(|it| it.get("groups"))
        .and_then(toml::Value::as_table);
    let group = groups.and_then(|groups| {
        groups.iter().find_map(|(group, values)| {
            let values = values.as_array()?;
            values
                .iter()
                .filter_map(toml::Value::as_str)
                .any(|value| value == name || Some(value) == cargo_name)
                .then_some(group.as_str())
        })
    });
    let configured = [Some(name), cargo_name, group, Some("default")]
        .into_iter()
        .flatten()
        .find_map(|key| {
            policy
                .and_then(|policy| policy.get(key))
                .and_then(toml::Value::as_str)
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
    let old_has_lock = old_lock.is_ok();
    let generated = (c_required || lock.is_file())
        .then(|| {
            snek_ffi::read(folder, snek_ffi::Caller::C)
                .map_err(anyhow::Error::msg)
                .map(|library| library.lock())
        })
        .transpose()?;
    if lock.is_file() {
        let saved = Lock::read(&fs::read_to_string(&lock)?).map_err(anyhow::Error::msg)?;
        ensure!(
            saved.text().map_err(anyhow::Error::msg)?
                == generated
                    .as_ref()
                    .context("generated API lock is missing")?
                    .text()
                    .map_err(anyhow::Error::msg)?,
            "{} is not the current generated API lock. Run `snek ffi {} --lang c --lock`",
            lock.display(),
            folder.display()
        );
    }
    ensure!(
        !c_required || lock.is_file(),
        "C-family publishing requires the current api.json lock"
    );
    if let Ok(old) = &old_lock {
        let old = Lock::read(old).map_err(anyhow::Error::msg)?;
        let changes = old
            .changes(
                generated
                    .as_ref()
                    .context("generated API lock is missing")?,
            )
            .map_err(anyhow::Error::msg)?;
        if !changes.breaks.is_empty() {
            level = Level::Breaking;
        } else if !changes.additions.is_empty() {
            level = Level::Additive;
        }
        for item in changes.breaks.iter().chain(&changes.additions) {
            println!("api: {item}");
        }
    } else if lock.is_file() {
        level = Level::Breaking;
        println!(
            "api: baseline has no api.json lock, so the current exported ABI is a breaking addition"
        );
    } else if old_has_lock {
        level = Level::Breaking;
        println!(
            "api: the current package has no api.json lock, so the baseline ABI cannot be preserved"
        );
    }
    let current_source =
        rattle_lower::library::Library::read(folder).map_err(anyhow::Error::msg)?;
    let names = current_source.crates.clone();
    let root_table: toml::Table = fs::read_to_string(repo.root.join("snek.toml"))?.parse()?;
    let url = root_table.get("mir_url").and_then(toml::Value::as_str);
    let cache = cache_dir()?;
    let old_archive = if library {
        let archive = archive_at(&repo.root, reference)?;
        let path = archive.path().join(relative(&repo.root, folder)?);
        let old_library =
            rattle_lower::library::Library::read(&path).map_err(anyhow::Error::msg)?;
        Some((archive, old_library))
    } else {
        None
    };
    let old_library = old_archive.as_ref().map(|(_, library)| library);
    if let Some(old_library) = &old_library {
        let old_names: BTreeSet<_> = old_library.crates.iter().collect();
        let current_names: BTreeSet<_> = names.iter().collect();
        if old_names.difference(&current_names).next().is_some() {
            level = Level::Breaking;
            for name in old_names.difference(&current_names) {
                println!("MIR: crate {name} was removed from the library");
            }
        }
        if current_names.difference(&old_names).next().is_some() {
            level = level.max(Level::Additive);
            for name in current_names.difference(&old_names) {
                println!("MIR: crate {name} was added to the library");
            }
        }
    }
    for name in names {
        let path = current_source
            .crate_folders
            .get(&name)
            .with_context(|| format!("no current folder for MIR crate {name}"))?;
        let relative_path = relative(&repo.root, path)?;
        let old = match baseline::load(reference, Path::new(&relative_path), &cache, url)? {
            Baseline::Loaded(package) => package,
            Baseline::OlderSchema { version } => {
                println!("{name}: baseline MIR schema {version} is older");
                continue;
            }
            Baseline::Missing => bail!("baseline {reference} has no MIR package for {name}"),
        };
        let now = load_current(path, &cache, url)?;
        let old_exports = if let Some(old_library) = &old_library {
            old_library
                .modules
                .iter()
                .filter(|module| module.of == name || module.name.as_deref() == Some(name.as_str()))
                .flat_map(|module| module.exports.clone())
                .collect()
        } else {
            exports_at(&repo.root, reference, path)?
        };
        let now_exports: Vec<String> = current_source
            .modules
            .iter()
            .filter(|module| module.of == name || module.name.as_deref() == Some(name.as_str()))
            .flat_map(|module| module.exports.clone())
            .collect();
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
        for note in &report.notes {
            println!("MIR note: {note}");
        }
        if !report.unchecked.is_empty() {
            println!("MIR unchecked: {}", report.unchecked.join(", "));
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

fn archive_at(root: &Path, reference: &str) -> Result<TempDir> {
    let output = Command::new("git")
        .args(["archive", "--format=tar", reference])
        .current_dir(root)
        .output()
        .with_context(|| format!("archive baseline {reference}"))?;
    ensure!(
        output.status.success(),
        "git archive {reference} failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let temp = TempDir::new()?;
    let mut archive = tar::Archive::new(&output.stdout[..]);
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_string_lossy().into_owned();
        validate_archive_path(&path, Path::new("git baseline"))?;
        ensure!(
            entry.header().entry_type().is_file() || entry.header().entry_type().is_dir(),
            "git archive contains unsupported entry {path}"
        );
        let destination = temp.path().join(&path);
        if entry.header().entry_type().is_dir() {
            fs::create_dir_all(destination)?;
        } else {
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)?;
            }
            entry.unpack(destination)?;
        }
    }
    Ok(temp)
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
    let path = root.join("snek");
    fs::create_dir_all(&path)?;
    Ok(path)
}
fn load_current(path: &Path, cache: &Path, url: Option<&str>) -> Result<Package> {
    let hash = hash_line(&fs::read(path.join("mir/rpkg.sha256"))?)?;
    let folder = cache.join("mir");
    fs::create_dir_all(&folder)?;
    let archive = folder.join(format!("{hash}.rpkg.zst"));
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
) -> Result<(Option<String>, Option<String>)> {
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
    let swift = swift
        .map(str::to_owned)
        .or_else(|| configured("swift_repo").map(str::to_owned));
    let go = go
        .map(str::to_owned)
        .or_else(|| configured("go_repo").map(str::to_owned));
    if languages.contains(&Language::Swift) {
        ensure!(
            swift.is_some(),
            "Swift publishing needs a destination repository"
        );
    }
    if languages.contains(&Language::Go) {
        ensure!(go.is_some(), "Go publishing needs a destination repository");
    }
    Ok((swift, go))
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
    if languages
        .iter()
        .any(|it| matches!(it, Language::Node | Language::Web))
    {
        run_required("npm", &["whoami".into()], None).context("npm credentials are unavailable")?;
    }
    if languages
        .iter()
        .any(|it| matches!(it, Language::C | Language::Cpp | Language::Swift))
    {
        run_required("gh", &["auth".into(), "status".into()], None)
            .context("GitHub credentials are unavailable")?;
    }
    Ok(())
}
#[allow(clippy::too_many_arguments)]
fn dispatch(
    repo: &Repo,
    metadata: &Metadata,
    artifacts: &BTreeMap<Language, Vec<PathBuf>>,
    languages: &[Language],
    swift: Option<&str>,
    go: Option<&str>,
    maven_group: Option<&str>,
    commit: &str,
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
            Language::Kotlin => maven(repo, metadata, files, maven_group, dry)?,
            Language::C | Language::Cpp => github_release(repo, metadata, files, commit, dry)?,
            Language::Swift => {
                github_release(repo, metadata, files, commit, dry)?;
                destination(
                    repo,
                    metadata,
                    files,
                    swift.context("Swift destination missing")?,
                    false,
                    commit,
                    dry,
                )?;
            }
            Language::Go => destination(
                repo,
                metadata,
                files,
                go.context("Go destination missing")?,
                true,
                commit,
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
    } else if npm_identity(file)
        .ok()
        .and_then(|(_, version)| Version::parse(&version).ok())
        .is_some_and(|version| !version.pre.is_empty())
    {
        args.extend(["--tag".into(), "next".into()]);
    } else if std::env::var_os("NPM_CONFIG_PROVENANCE").is_some_and(|value| value == "true")
        || std::env::var_os("ACTIONS_ID_TOKEN_REQUEST_URL").is_some()
    {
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
fn maven(
    repo: &Repo,
    metadata: &Metadata,
    files: &[PathBuf],
    configured_group: Option<&str>,
    dry: bool,
) -> Result<()> {
    let table: toml::Table = fs::read_to_string(repo.root.join("snek.toml"))?.parse()?;
    let group = configured_group
        .or_else(|| {
            table
                .get("release")
                .and_then(toml::Value::as_table)
                .and_then(|it| it.get("ffi"))
                .and_then(toml::Value::as_table)
                .and_then(|it| it.get(&metadata.name))
                .and_then(toml::Value::as_table)
                .and_then(|it| it.get("maven_group"))
                .and_then(toml::Value::as_str)
        })
        .unwrap_or("ai.kixel");
    let release = table
        .get("release")
        .and_then(toml::Value::as_table)
        .and_then(|it| it.get("ffi"))
        .and_then(toml::Value::as_table)
        .and_then(|it| it.get(&metadata.name))
        .and_then(toml::Value::as_table);
    let url = release
        .and_then(|it| it.get("maven_url"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .or_else(|| std::env::var("MAVEN_REPOSITORY_URL").ok());
    if !dry {
        ensure!(
            url.is_some(),
            "Kotlin publishing needs release.ffi.{}.maven_url or MAVEN_REPOSITORY_URL",
            metadata.name
        );
    }
    let temporary = TempDir::new()?;
    for file in files {
        let extension = file
            .extension()
            .and_then(|it| it.to_str())
            .unwrap_or_default();
        ensure!(
            matches!(extension, "jar" | "aar"),
            "unsupported Maven artifact {}",
            file.display()
        );
        let packaging = extension;
        let pom = temporary.path().join(format!("{packaging}.pom"));
        let pom_text = format!(
            "<project xmlns=\"http://maven.apache.org/POM/4.0.0\"><modelVersion>4.0.0</modelVersion><groupId>{group}</groupId><artifactId>{}</artifactId><version>{}</version><packaging>{packaging}</packaging></project>\n",
            metadata.name, metadata.version
        );
        fs::write(&pom, pom_text)?;
        if dry {
            println!(
                "maven validate {group}:{}:{}, {packaging}, {}",
                metadata.name,
                metadata.version,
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
                    format!("-Dpackaging={packaging}"),
                    format!("-DpomFile={}", pom.display()),
                    format!(
                        "-Durl={}",
                        url.as_deref().context("Maven deployment URL missing")?
                    ),
                    "-DrepositoryId=central".into(),
                ],
                None,
            )?;
        }
    }
    Ok(())
}
fn github_release(
    repo: &Repo,
    metadata: &Metadata,
    files: &[PathBuf],
    commit: &str,
    dry: bool,
) -> Result<()> {
    let tag = format!("{}-ffi-v{}", metadata.name, metadata.version);
    let sums = files.iter().any(|file| {
        file.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with("-c.tar.gz") || name.ends_with("-cpp.tar.gz"))
    });
    if dry {
        println!(
            "gh release upload {tag}{}",
            if sums { " SHA256SUMS" } else { "" }
        );
        return Ok(());
    }
    let status = Command::new("gh")
        .args(["release", "view", &tag])
        .current_dir(&repo.root)
        .status()?;
    let action = if status.success() { "upload" } else { "create" };
    let mut upload = files.to_vec();
    let temp = if sums {
        let temp = TempDir::new()?;
        let sums_path = temp.path().join("SHA256SUMS");
        let mut text = String::new();
        for file in files {
            text.push_str(&format!(
                "{}  {}\n",
                hex(Sha256::digest(&fs::read(file)?)),
                file.file_name()
                    .context("artifact has no filename")?
                    .to_string_lossy()
            ));
        }
        fs::write(&sums_path, text)?;
        upload.push(sums_path);
        Some(temp)
    } else {
        None
    };
    let mut args = vec!["release".into(), action.into(), tag];
    if action == "create" {
        args.extend(["--verify-tag".into(), "--target".into(), commit.into()]);
    }
    args.extend(upload.iter().map(|it| it.display().to_string()));
    if action == "upload" {
        args.push("--clobber".into());
    }
    let result = run_required("gh", &args, Some(&repo.root));
    drop(temp);
    result
}
fn destination(
    repo: &Repo,
    metadata: &Metadata,
    files: &[PathBuf],
    remote: &str,
    go: bool,
    _commit: &str,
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
        unpack_tar_safe(archive, &unpack)?;
        copy_tree(&unpack, &clone)?;
        let module = format!("module {}\n", go_module_path(remote)?);
        let go_mod = clone.join("go.mod");
        if go_mod.is_file() {
            let text = fs::read_to_string(&go_mod)?;
            let mut lines: Vec<_> = text.lines().collect();
            if let Some(line) = lines
                .iter_mut()
                .find(|line| line.trim_start().starts_with("module "))
            {
                *line = module.trim_end();
            } else {
                lines.insert(0, module.trim_end());
            }
            fs::write(go_mod, format!("{}\n", lines.join("\n")))?;
        }
    } else {
        unpack_zip_safe(archive, &clone)?;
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
    let branch = Command::new("git")
        .args([
            "-C",
            clone.to_str().context("destination path is not UTF-8")?,
            "symbolic-ref",
            "--short",
            "HEAD",
        ])
        .output()?;
    let branch = if branch.status.success() {
        String::from_utf8(branch.stdout)?.trim().to_owned()
    } else {
        "main".to_owned()
    };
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
        &[
            "-C".into(),
            clone.display().to_string(),
            "tag".into(),
            tag.clone(),
        ],
        None,
    )?;
    run_required(
        "git",
        &[
            "-C".into(),
            clone.display().to_string(),
            "push".into(),
            "--atomic".into(),
            format!("HEAD:refs/heads/{branch}"),
            format!("HEAD:refs/tags/{tag}"),
            "origin".into(),
        ],
        None,
    )
}

fn go_module_path(remote: &str) -> Result<String> {
    let mut path = remote.trim().trim_end_matches('/').to_owned();
    if let Some(rest) = path.strip_prefix("https://") {
        path = rest.to_owned();
    } else if let Some(rest) = path.strip_prefix("http://") {
        path = rest.to_owned();
    } else if let Some(rest) = path.strip_prefix("git@") {
        path = rest.replace(':', "/");
    }
    if let Some(rest) = path.strip_suffix(".git") {
        path = rest.to_owned();
    }
    ensure!(
        path.split('/').count() >= 3 && !path.chars().any(char::is_whitespace),
        "Go destination {remote} is not a repository import path"
    );
    Ok(path)
}

fn unpack_tar_safe(archive: &Path, destination: &Path) -> Result<()> {
    let mut archive_reader = tar::Archive::new(GzDecoder::new(File::open(archive)?));
    for entry in archive_reader.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_string_lossy().into_owned();
        validate_archive_path(&path, archive)?;
        ensure!(
            entry.header().entry_type().is_file() || entry.header().entry_type().is_dir(),
            "{} contains unsupported archive entry {path}",
            archive.display()
        );
        let target = destination.join(&path);
        if entry.header().entry_type().is_dir() {
            fs::create_dir_all(target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            entry.unpack(target)?;
        }
    }
    Ok(())
}

fn unpack_zip_safe(archive: &Path, destination: &Path) -> Result<()> {
    let mut zip = ZipArchive::new(File::open(archive)?)?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        let path = entry.name()?.to_string();
        validate_archive_path(&path, archive)?;
        ensure!(
            entry.is_file() || entry.is_dir(),
            "{} contains unsupported archive entry {path}",
            archive.display()
        );
        if entry.is_dir() {
            fs::create_dir_all(destination.join(&path))?;
        } else {
            let target = destination.join(&path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut output = File::create(target)?;
            std::io::copy(&mut entry, &mut output)?;
        }
    }
    Ok(())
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
    let mut remote_sha = None;
    for line in remote.lines() {
        let Some((sha, reference)) = line.split_once('\t') else {
            continue;
        };
        if reference == format!("refs/tags/{tag}^{{}}")
            || (reference == format!("refs/tags/{tag}") && remote_sha.is_none())
        {
            remote_sha = Some(sha);
        }
    }
    if let Some(existing) = remote_sha {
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
    use std::io::Write;

    fn git_test(root: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
            .args(args)
            .current_dir(root)
            .output()
            .expect("start git");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("git output")
            .trim()
            .to_owned()
    }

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

    #[test]
    fn baseline_discovery_accepts_lightweight_and_annotated_tags() {
        let root = tempfile::tempdir().expect("temporary checkout");
        fs::write(root.path().join("file"), "release").expect("write file");
        git_test(root.path(), &["init", "-q"]);
        git_test(root.path(), &["add", "."]);
        git_test(root.path(), &["commit", "-qm", "release"]);
        let bare = tempfile::tempdir().expect("bare remote");
        git_test(bare.path(), &["init", "--bare", "-q"]);
        git_test(
            root.path(),
            &["remote", "add", "origin", bare.path().to_str().unwrap()],
        );
        git_test(root.path(), &["push", "-q", "origin", "HEAD"]);
        git_test(root.path(), &["tag", "demo-ffi-v1.0.0"]);
        git_test(root.path(), &["push", "-q", "origin", "demo-ffi-v1.0.0"]);
        let found = discover_baseline(root.path(), "demo", "1.1.0", None, false)
            .expect("discover baseline");
        assert_eq!(found.as_deref(), Some("demo-ffi-v1.0.0"));
        git_test(
            root.path(),
            &["tag", "-a", "demo-ffi-v1.0.1", "-m", "annotated"],
        );
        git_test(root.path(), &["push", "-q", "origin", "demo-ffi-v1.0.1"]);
        let found = discover_baseline(root.path(), "demo", "1.1.0", None, false)
            .expect("discover annotated baseline");
        assert_eq!(found.as_deref(), Some("demo-ffi-v1.0.1"));
    }

    #[test]
    fn source_tag_pushes_a_missing_remote_tag() {
        let root = tempfile::tempdir().expect("temporary checkout");
        fs::write(root.path().join("file"), "release").expect("write file");
        git_test(root.path(), &["init", "-q"]);
        git_test(root.path(), &["add", "."]);
        git_test(root.path(), &["commit", "-qm", "release", "--allow-empty"]);
        let commit = git_test(root.path(), &["rev-parse", "HEAD"]);
        let bare = tempfile::tempdir().expect("bare remote");
        git_test(bare.path(), &["init", "--bare", "-q"]);
        git_test(
            root.path(),
            &["remote", "add", "origin", bare.path().to_str().unwrap()],
        );
        git_test(root.path(), &["push", "-q", "origin", "HEAD"]);
        source_tag(
            root.path(),
            "demo",
            "1.0.0",
            &git_test(root.path(), &["rev-parse", "HEAD"]),
        )
        .expect("push source tag");
        let remote = git_test(root.path(), &["ls-remote", "--tags", "origin"]);
        assert!(remote.contains("refs/tags/demo-ffi-v1.0.0"));
        assert_eq!(git_test(root.path(), &["rev-parse", "HEAD"]), commit);
    }

    #[test]
    fn wheel_record_and_attestation_are_verified_together() {
        let dir = tempfile::tempdir().expect("temporary archive");
        let path = dir.path().join("demo-1.0.0-cp311.whl");
        let mut writer = zip::ZipWriter::new(File::create(&path).expect("create wheel"));
        let options = zip::write::SimpleFileOptions::default();
        let body = b"body";
        writer
            .start_file("demo/file.py", options)
            .expect("wheel file");
        writer.write_all(body).expect("wheel body");
        let digest = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(snek::Digest::of(body).as_bytes());
        let record = format!(
            "demo/file.py,sha256={digest},{}\ndemo-1.0.0.dist-info/RECORD,,\n",
            body.len()
        );
        writer
            .start_file("demo-1.0.0.dist-info/RECORD", options)
            .expect("record");
        writer.write_all(record.as_bytes()).expect("record body");
        let attestation = serde_json::json!({
            "name": "demo", "version": "1.0.0", "source_commit": "commit",
            "crate": "demo", "mir": "mir", "files": {"demo/file.py": snek::Digest::of(body).to_string()}
        });
        writer
            .start_file("demo-1.0.0.dist-info/snek-ffi.json", options)
            .expect("attestation");
        writer
            .write_all(attestation.to_string().as_bytes())
            .expect("attestation body");
        writer.finish().expect("finish wheel");
        verify_artifact(
            &path,
            "demo",
            "1.0.0",
            "commit",
            &BTreeMap::from([(String::from("demo"), String::from("mir"))]),
        )
        .expect("verify wheel");
    }

    #[test]
    fn destination_import_paths_are_normalized() {
        assert_eq!(
            go_module_path("https://github.com/kixel-ai/demo.git").unwrap(),
            "github.com/kixel-ai/demo"
        );
        assert_eq!(
            go_module_path("git@github.com:kixel-ai/demo.git").unwrap(),
            "github.com/kixel-ai/demo"
        );
        assert!(go_module_path("./demo").is_err());
    }
}
