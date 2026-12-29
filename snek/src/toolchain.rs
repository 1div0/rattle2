//! Fetches and verifies the pinned source and standard library bundle.

use crate::http;
use crate::repo::{Pins, output};
use crate::store::{Store, hash};
use anyhow::{Context, Result, ensure};
use snek::Digest;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(test)]
mod test;

/// Our fork, which has the source of every commit that we pin.
const SOURCE: &str = "https://github.com/kixel-ai/rattle";

pub(crate) const STDLIB_MANIFEST: &str = "stdlib.manifest.sha256";

/// Shares the run's pin list without sharing a namespace with any step key.
pub fn commit_key(commit: &str) -> Digest {
    Digest::of_parts([b"rattle-commit\0".as_slice(), commit.as_bytes()])
}

/// Whether the pinned Rattle is here.
pub fn is_here(pins: &Pins) -> bool {
    pins.checkout.exists() && pins.stdlib.exists()
}

/// Gets the pinned Rattle, unless it is here: its source, and our bundle of this host's compiler and its proven standard library.
/// Each has to have its pinned hash. What is in place never changes, and others may use it.
pub fn fetch(pins: &Pins, store: &Store) -> Result<()> {
    store.toolchain(&pins.commit)?;
    if pins.stdlib.exists() {
        migrate(&pins.stdlib, &pins.stdlib_hash)?;
    }
    if is_here(pins) {
        return check(pins, &pins.stdlib);
    }
    let cache = pins.checkout.parent().context("it is in the cache")?;
    fs::create_dir_all(cache)?;
    // Each run has a folder of its own, so none can disturb another.
    let work = tempfile::Builder::new().prefix("work.").tempdir_in(cache)?;
    if !pins.stdlib.exists() {
        eprintln!("getting Rattle's compiler and standard library, of 450 MB");
        let bundle = download(pins, work.path())?;
        unpack(&bundle, pins, work.path())?;
        let staged = work.path().join("stdlib");
        if legacy(&pins.stdlib_hash).is_none() {
            fs::rename(&bundle, pins.stdlib.with_extension("tar.zst"))?;
        }
        ensure!(
            hash(&File::open(staged.join("rattle"))?)? == pins.compiler,
            "bundle compiler is not the pinned one"
        );
        settle(&staged, &pins.stdlib)?;
    }
    check(pins, &pins.stdlib)?;
    if !pins.checkout.exists() {
        eprintln!("getting Rattle's source");
        let new = work.path().join("new");
        source(&pins.commit, &new)?;
        let build = new.join("rattle/build");
        fs::create_dir(&build)?;
        let compiler = build.join("rattle");
        // It keeps its mode, which lets it run.
        fs::copy(pins.stdlib.join("rattle"), &compiler)?;
        settle(&new, &pins.checkout)?;
    }
    Ok(())
}

/// That the compiler in the bundle is the pinned one, also in a bundle that was here for another pin.
fn check(pins: &Pins, folder: &Path) -> Result<()> {
    let found = hash(&File::open(folder.join("rattle"))?)?;
    ensure!(
        found == pins.compiler,
        "the compiler in {} has the hash {found}, and not the pinned {}",
        folder.display(),
        pins.compiler
    );
    verify_manifest(&pins.stdlib, &pins.stdlib_hash)?;
    Ok(())
}

/// The three archives published before the manifest was included. These are the
/// hashes of their sorted inventories, computed from the SHA-256 checked archives.
fn legacy(archive: &str) -> Option<&'static str> {
    Some(match archive {
        "8cc90c5a440c35a05e797c2b179a55565a4cb7a6ce29f0799b7306fa1e7051b2" => {
            "42bcc846e383bd53fb3044d8dd1d3c0771d5a697c48af9ae88522125ba341741"
        }
        "ebbd50148c80014beba8531d73aa436541fb93249cdf5f8f6e5149ebf9a2b2f2" => {
            "7a1945c4978d58893a04d890bf9a66fef34a2592303cd1c5acbc1769e082cce3"
        }
        "280cfdab2b27bf14b18e5c429b6473d71fc71d0e789c6e1d128377eee98bb16f" => {
            "f1ec6360e2cc7fb1fa153b2e6031151fab40aceffd933feb4db019295f18e15b"
        }
        _ => return None,
    })
}

fn inventory(root: &Path) -> Result<String> {
    fn walk(root: &Path, dir: &Path, files: &mut BTreeMap<String, Digest>) -> Result<()> {
        ensure!(
            dir.symlink_metadata()?.is_dir(),
            "{} isn't a directory",
            dir.display()
        );
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                walk(root, &path, files)?;
            } else {
                ensure!(
                    entry.file_type()?.is_file(),
                    "{} isn't a regular file",
                    path.display()
                );
                let name = path
                    .strip_prefix(root)?
                    .to_str()
                    .context("non-UTF8 stdlib path")?;
                ensure!(
                    !name.contains(['\\', '\n', '\r']),
                    "invalid stdlib path {name:?}"
                );
                if name != STDLIB_MANIFEST {
                    files.insert(name.to_owned(), hash(&File::open(&path)?)?);
                }
            }
        }
        Ok(())
    }
    let mut files = BTreeMap::new();
    walk(root, root, &mut files)?;
    ensure!(files.contains_key("rattle"), "missing stdlib compiler");
    let mut text = String::new();
    for (name, digest) in files {
        writeln!(text, "{digest}  {name}")?;
    }
    Ok(text)
}

// For other pins retain the compressed archive and authenticate the embedded
// inventory against it. Never trust a second checksum from the writable cache.
pub(crate) fn manifest_pin(root: &Path, archive: &str) -> Result<Digest> {
    if let Some(pin) = legacy(archive) {
        return Ok(pin.parse()?);
    }
    let bundle = root.with_extension("tar.zst");
    let file = File::open(&bundle).with_context(|| {
        format!(
            "can't check {} without its archive {}. Delete the folder and run `snek toolchain` to get both",
            root.display(),
            bundle.display()
        )
    })?;
    ensure!(
        hash(&file)?.to_string() == archive,
        "{} isn't the pinned archive",
        bundle.display()
    );
    let mut tar = tar::Archive::new(zstd::Decoder::new(File::open(bundle)?)?);
    for entry in tar.entries()? {
        let mut entry = entry?;
        if entry.path()?.as_ref() == Path::new("stdlib/stdlib.manifest.sha256") {
            ensure!(
                entry.header().entry_type().is_file(),
                "invalid stdlib manifest"
            );
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut bytes)?;
            return Ok(Digest::of(&bytes));
        }
    }
    anyhow::bail!("pinned bundle lacks {STDLIB_MANIFEST}")
}

pub(crate) fn verify_manifest(root: &Path, archive: &str) -> Result<()> {
    let pin = manifest_pin(root, archive)?;
    let path = root.join(STDLIB_MANIFEST);
    let actual = inventory(root)?;
    ensure!(
        Digest::of(actual.as_bytes()) == pin,
        "{} differs from the pinned stdlib",
        root.display()
    );
    ensure!(
        fs::read(&path)? == actual.as_bytes(),
        "{} differs from the pinned manifest",
        path.display()
    );
    Ok(())
}

/// Only the old, pinned archives may acquire a manifest. Check the whole tree
/// before installing it, including when upgrading an existing read-only cache.
fn migrate(root: &Path, archive: &str) -> Result<()> {
    let Some(pin) = legacy(archive) else {
        return Ok(());
    };
    let path = root.join(STDLIB_MANIFEST);
    if path.try_exists()? {
        return Ok(());
    }
    let actual = inventory(root)?;
    ensure!(
        Digest::of(actual.as_bytes()).to_string() == pin,
        "{} differs from the pinned stdlib",
        root.display()
    );
    let parent = root.parent().context("missing cache root")?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    std::io::Write::write_all(&mut staged, actual.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        staged
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o444))?;
        fs::set_permissions(root, fs::Permissions::from_mode(0o755))?;
    }
    let installed = staged.persist_noclobber(&path);
    freeze_root(root)?;
    if let Err(error) = installed
        && error.error.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(error.into());
    }
    Ok(())
}

pub(crate) fn verify_cached(root: &Path, damaged: &mut Vec<String>) -> Result<()> {
    if !root.try_exists()? {
        return Ok(());
    }
    for commit in fs::read_dir(root)? {
        let commit = commit?;
        if !commit.file_type()?.is_dir() {
            continue;
        }
        for entry in fs::read_dir(commit.path())? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(pin) = name.to_str().and_then(|it| it.strip_prefix("stdlib-")) else {
                continue;
            };
            // The archive beside a library, or what an unpacking left when it ended early, which nothing reads.
            if pin.parse::<Digest>().is_err() {
                continue;
            }
            if let Err(error) = verify_manifest(&entry.path(), pin) {
                damaged.push(format!("{}: {error:#}", entry.path().display()));
            }
        }
    }
    Ok(())
}

/// Puts a finished folder in its place, or finds that another run did.
fn settle(from: &Path, to: &Path) -> Result<()> {
    freeze(from)?;
    match fs::rename(from, to) {
        Ok(()) => freeze_root(to),
        Err(_) if to.exists() => Ok(()),
        it => it.with_context(|| format!("can't put {} in place", to.display())),
    }
}

fn freeze(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                let path = entry.path();
                freeze(&path)?;
                fs::set_permissions(path, fs::Permissions::from_mode(0o555))?;
            } else if entry.file_type()?.is_file() {
                let mode = entry.metadata()?.permissions().mode();
                fs::set_permissions(
                    entry.path(),
                    fs::Permissions::from_mode(if mode & 0o111 != 0 { 0o555 } else { 0o444 }),
                )?;
            }
        }
    }
    Ok(())
}

fn freeze_root(path: &Path) -> Result<()> {
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    #[cfg(unix)]
    fs::set_permissions(path, fs::Permissions::from_mode(0o555))?;
    Ok(())
}

fn key(pins: &Pins) -> String {
    format!("stdlib-{}.tar.zst", pins.stdlib_hash)
}

fn download(pins: &Pins, work: &Path) -> Result<PathBuf> {
    let base = pins
        .mir_url
        .as_deref()
        .context("mir_url must be set in snek.toml")?;
    let url = format!("{}/{}", base.trim_end_matches('/'), key(pins));
    let path = work.join("stdlib.tar.zst");
    http::get(&url, &path)?;
    Ok(path)
}

fn verify(bundle: &Path, pins: &Pins) -> Result<()> {
    let found = hash(&File::open(bundle)?)?.to_string();
    ensure!(
        found == pins.stdlib_hash,
        "the bundle has the hash {found}, and not the pinned {}",
        pins.stdlib_hash
    );
    Ok(())
}

fn unpack(bundle: &Path, pins: &Pins, work: &Path) -> Result<()> {
    verify(bundle, pins)?;
    tar::Archive::new(zstd::Decoder::new(File::open(bundle)?)?).unpack(work)?;
    let staged = work.join("stdlib");
    if legacy(&pins.stdlib_hash).is_some() {
        migrate(&staged, &pins.stdlib_hash)?;
    }
    ensure!(
        fs::read(staged.join(STDLIB_MANIFEST))? == inventory(&staged)?.as_bytes(),
        "invalid {STDLIB_MANIFEST}"
    );
    Ok(())
}

/// The files of this commit of Rattle's, without Git's own.
fn source(commit: &str, to: &Path) -> Result<()> {
    let git = |words: &[&str]| {
        let mut git = Command::new("git");
        // A hook that runs `snek` has these, and they name the user's own repository.
        for (name, _) in std::env::vars_os() {
            if name.as_encoded_bytes().starts_with(b"GIT_") {
                git.env_remove(name);
            }
        }
        output(
            git.args(["-c", "core.hooksPath=/dev/null", "-C"])
                .arg(to)
                .args(words),
        )
    };
    fs::create_dir(to)?;
    git(&["init", "-q", "--template="])?;
    fs::create_dir_all(to.join(".git/info"))?;
    fs::write(
        to.join(".git/info/attributes"),
        "* -text -ident -filter -working-tree-encoding\n",
    )?;
    git(&["fetch", "-q", "--depth", "1", SOURCE, commit])?;
    git(&["checkout", "-q", "--detach", "FETCH_HEAD"])?;
    let head = git(&["rev-parse", "HEAD"])?;
    ensure!(
        head.trim() == commit,
        "Git gave {} instead of {commit}",
        head.trim()
    );
    Ok(fs::remove_dir_all(to.join(".git"))?)
}
