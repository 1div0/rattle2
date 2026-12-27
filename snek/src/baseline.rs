//! Load a Rattle package from a Git baseline without changing Git state.

use anyhow::{Context, Result, bail, ensure};
use rattle_ir::pkg::{self, Package};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::Command;
use tempfile::NamedTempFile;

/// The baseline state used by release checks.
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum Baseline {
    Loaded(Package),
    Missing,
    OlderSchema { version: u32 },
}

/// Load a package named by `mir/rpkg.sha256` at `reference`.
///
/// The reference is read with `git show`, so this helper never checks out or edits a
/// worktree. `cache` is normally `~/.cache/snek`; a missing object is fetched from
/// `mir_url` and installed atomically.
pub fn load(
    reference: &str,
    crate_path: &Path,
    cache: &Path,
    mir_url: Option<&str>,
) -> Result<Baseline> {
    let relative = crate_path.join("mir/rpkg.sha256");
    let relative = relative.to_str().context("baseline path is not UTF-8")?;
    let output = Command::new("git")
        .args(["show", &format!("{reference}:{relative}")])
        .output()
        .with_context(|| format!("can't read baseline {reference}"))?;
    if !output.status.success() {
        return Ok(Baseline::Missing);
    }
    load_hash(&output.stdout, cache, mir_url)
}

/// Load a baseline from an unpacked crate archive directory.
pub fn load_from_archive(
    archive: &Path,
    crate_path: &Path,
    cache: &Path,
    mir_url: Option<&str>,
) -> Result<Baseline> {
    let path = archive.join(crate_path).join("mir/rpkg.sha256");
    match fs::read(&path) {
        Ok(bytes) => load_hash(&bytes, cache, mir_url),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Baseline::Missing),
        Err(error) => Err(error).with_context(|| format!("can't read {}", path.display())),
    }
}

fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|it| it.is_ascii_hexdigit())
}

fn load_hash(hash_file: &[u8], cache: &Path, mir_url: Option<&str>) -> Result<Baseline> {
    let text = std::str::from_utf8(hash_file).context("baseline rpkg.sha256 is not UTF-8")?;
    let hash = text.lines().find_map(|line| {
        let (hash, name) = line.split_once("  ")?;
        (name == rattle_ir::proof::PACKAGE && is_hash(hash)).then_some(hash)
    });
    let Some(hash) = hash else {
        bail!(
            "baseline rpkg.sha256 has no valid hash of {}",
            rattle_ir::proof::PACKAGE
        )
    };
    let folder = cache.join("mir");
    fs::create_dir_all(&folder).with_context(|| format!("can't create {}", folder.display()))?;
    let path = folder.join(format!("{hash}.rpkg.zst"));
    if !path.is_file() {
        let base = mir_url
            .context("baseline package is absent and mir_url is not configured")?
            .trim_end_matches('/');
        let url = format!("{base}/{hash}.rpkg.zst");
        let temporary = NamedTempFile::new_in(&folder)?;
        crate::http::get(&url, temporary.path())?;
        temporary
            .persist(&path)
            .map_err(|error| error.error)
            .with_context(|| format!("can't install {}", path.display()))?;
    }
    let packed = fs::read(&path).with_context(|| format!("can't read {}", path.display()))?;
    let mut decoder = zstd::Decoder::new(&packed[..]).context("baseline MIR is not zstd")?;
    let mut json = Vec::new();
    decoder
        .read_to_end(&mut json)
        .context("can't unpack baseline MIR")?;
    let version = serde_json::from_slice::<serde_json::Value>(&json)
        .ok()
        .and_then(|value| {
            value
                .get("schema_version")
                .and_then(serde_json::Value::as_u64)
        })
        .and_then(|it| u32::try_from(it).ok())
        .context("baseline MIR has no schema_version")?;
    if version < pkg::SCHEMA_VERSION {
        return Ok(Baseline::OlderSchema { version });
    }
    ensure!(
        version == pkg::SCHEMA_VERSION,
        "baseline MIR schema version {version} is newer than {}",
        pkg::SCHEMA_VERSION
    );
    Ok(Baseline::Loaded(
        Package::read(&json).map_err(|error| anyhow::anyhow!(error))?,
    ))
}

/// The same loader for an already available package object.
pub fn load_bytes(bytes: &[u8]) -> Result<Baseline> {
    let version = serde_json::from_slice::<serde_json::Value>(bytes)?
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        .and_then(|it| u32::try_from(it).ok())
        .context("package has no schema_version")?;
    if version < pkg::SCHEMA_VERSION {
        return Ok(Baseline::OlderSchema { version });
    }
    Ok(Baseline::Loaded(
        Package::read(bytes).map_err(|error| anyhow::anyhow!(error))?,
    ))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn missing_schema_is_reported_as_older() {
        let result = load_bytes(br#"{"schema_version":0}"#).expect("version is readable");
        assert!(matches!(result, Baseline::OlderSchema { version: 0 }));
    }

    #[test]
    fn current_schema_requires_a_package() {
        let result =
            load_bytes(format!(r#"{{"schema_version":{}}}"#, pkg::SCHEMA_VERSION).as_bytes());
        assert!(result.is_err());
    }
}
