//! Compile an app's crates together, with one copy of the standard library.

use crate::repo::Repo;
use anyhow::{Context, Result, anyhow, bail, ensure};
use clap::Args;
use mir2llvm::web::{Built, Level, Source};
use rattle_ir::proof;
use snek::manifest::Manifest;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Args)]
pub struct Task {
    /// Crates whose values can pass between them without copying
    #[arg(required = true, value_name = "CRATE")]
    crates: Vec<String>,
    /// Include interpreter harnesses and cases modules for replay
    #[arg(long)]
    include_tests: bool,
    /// Optimize for the smallest package instead of speed
    #[arg(long)]
    size: bool,
    /// Destination for index.wasm, index.json, index.mjs, shared.mjs, index.d.ts and index.d.mts
    #[arg(long, value_name = "FOLDER", default_value = ".tmp/js")]
    out: PathBuf,
}

pub fn run(task: Task) -> Result<()> {
    let repo = Repo::find()?;
    let manifest = repo.manifest()?;
    let folders: Vec<_> = task
        .crates
        .iter()
        .map(|name| manifest.folder(name).map(str::to_owned))
        .collect::<std::result::Result<_, _>>()?;
    let needs_external = folders
        .iter()
        .flat_map(|it| manifest.chain(it).into_iter().flatten())
        .any(|it| manifest.outside(&it).is_some());
    let (manifest, externals) = if needs_external {
        crate::external::resolve(manifest, &crate::caches()?.join("snek"), &[])?
    } else {
        (manifest, crate::external::Externals::default())
    };
    let mut sources = Vec::new();
    for folder in folders {
        let path = externals
            .place(&folder)
            .map(Path::to_path_buf)
            .unwrap_or_else(|| repo.folder(&folder));
        let exports = exports(&manifest, &folder, task.include_tests)?;
        let texts = texts(&repo, &manifest, &externals, &path)?;
        let package = proof::package(&path).map_err(|it| anyhow!(it))?;
        sources.push(Source::new(package, exports, &texts).map_err(|it| anyhow!(it))?);
    }
    let source = Source::join(sources).map_err(|it| anyhow!(it))?;
    let level = if task.size { Level::Size } else { Level::Speed };
    let work = tempfile::tempdir().context("can't create a web build folder")?;
    Built::new(&source, "", level, work.path())
        .map_err(|it| anyhow!(it))?
        .write(&task.out)
        .map_err(|it| anyhow!(it))
}

fn exports(manifest: &Manifest, folder: &str, include_tests: bool) -> Result<Vec<String>> {
    if let Some(rs) = manifest.rs(folder) {
        let mut exports = rs.exports.clone();
        if !include_tests {
            exports.retain(|path| {
                !rs.interpreted.iter().any(|it| it == path)
                    && (manifest.js(folder).is_some() || !path.contains("::cases::"))
            });
            ensure!(
                !exports.is_empty(),
                "{} has only test exports, use --include-tests",
                manifest.path(folder)
            );
        }
        return Ok(exports);
    }
    if let Some(js) = manifest.js(folder)
        && !js.exports.is_empty()
    {
        return Ok(js.exports.keys().cloned().collect());
    }
    bail!(
        "{} has no exports in an [rs] or a [js]",
        manifest.path(folder)
    )
}

/// Read and verify the .rt files named by a package's proof. The names may point at files in the
/// checkout, at a crate bundled by snek, or at a pinned external checkout.
fn texts(
    repo: &Repo,
    manifest: &Manifest,
    externals: &crate::external::Externals,
    folder: &Path,
) -> Result<Vec<(String, String)>> {
    let hashes = folder.join("mir/sources.sha256");
    let all =
        fs::read_to_string(&hashes).with_context(|| format!("can't read {}", hashes.display()))?;
    let mut texts = Vec::new();
    for line in all.lines() {
        let (hash, path) = line
            .split_once("  ")
            .with_context(|| format!("{} has the line {}", hashes.display(), line))?;
        if !path.ends_with(".rt") {
            continue;
        }
        let bytes = source_file(repo, manifest, externals, path)?;
        ensure!(
            proof::hash_of(&bytes) == hash,
            "{path} isn't what the proof of its MIR read"
        );
        let text = String::from_utf8(bytes).with_context(|| format!("{path} isn't UTF-8"))?;
        texts.push((path.to_owned(), text));
    }
    Ok(texts)
}

fn source_file(
    repo: &Repo,
    manifest: &Manifest,
    externals: &crate::external::Externals,
    path: &str,
) -> Result<Vec<u8>> {
    if let Some((commit, inside)) = path.split_once(':')
        && commit.len() == 40
        && commit.bytes().all(|it| it.is_ascii_hexdigit())
    {
        for folder in manifest
            .crates()
            .filter(|it| manifest.outside(it).is_some())
        {
            let Some(from) = manifest.outside(folder).map(|it| &it.from) else {
                continue;
            };
            if from.rev != commit {
                continue;
            }
            let Some(place) = externals.place(folder) else {
                continue;
            };
            let mut root = place.to_owned();
            for _ in from.path.split('/').filter(|it| !it.is_empty()) {
                root.pop();
            }
            let candidate = root.join(inside);
            if candidate.is_file() {
                return fs::read(&candidate)
                    .with_context(|| format!("can't read {}", candidate.display()));
            }
        }
    }
    let candidate = repo.root.join(path);
    if candidate.is_file() {
        return fs::read(&candidate).with_context(|| format!("can't read {}", candidate.display()));
    }
    if let Some(inside) = path.strip_prefix("rattle/")
        && let Some((crate_name, file)) = inside.split_once('/')
        && let Some(found) = crate::bundle::crate_at(crate_name)
            .into_iter()
            .flatten()
            .find(|(name, _)| *name == file)
            .map(|(_, bytes)| bytes.to_vec())
    {
        return Ok(found);
    }
    bail!("there is no {path} in the checkout, its bundle or its pinned externals")
}
