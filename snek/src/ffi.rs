//! `snek ffi`: bindings that `snek-ffi` writes for a proven crate, or for a library of several. Only this module uses `snek-ffi`, so no edit to it makes a
//! proof stale.

use crate::bundle;
use crate::repo::Repo;
use anyhow::{Context, Result, anyhow, bail, ensure};
use clap::{Args, ValueEnum};
use snek::manifest::{Manifest, name_of};
use snek_ffi::lock::Lock;
use snek_ffi::rattle::names::Names;
use snek_ffi::{Caller, Files, Library};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

mod pack;

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Language {
    /// The C functions, as Rattle in `rattle/CRATE_c`, and their header
    C,
    /// C++23 over the C ABI, with that
    Cpp,
    /// Go over the C ABI, with that, through cgo
    Go,
    /// Swift over the C ABI, with its Clang module
    Swift,
    /// A Python package, and the functions of its extension, as Rattle in `rattle/CRATE_py` and `rattle/CRATE_pyraw`
    Python,
    /// Kotlin/JVM and Android wrappers with a direct JNI Rattle module
    Kotlin,
    /// A Node-API addon for Node, Bun and Deno, as Rattle in `rattle/CRATE_node` and `rattle/CRATE_node_raw`, and the JavaScript
    /// package around it, with the API that `snek js` gives
    Node,
    /// The package of a TurboModule for React Native, with the API that `snek js` gives, and the same Rattle as for `node`
    ReactNative,
    /// The WebAssembly package that `snek js` writes, for npm consumers
    Web,
}

impl Language {
    fn caller(&self) -> Caller {
        match self {
            Language::C | Language::Cpp | Language::Go | Language::Swift => Caller::C,
            Language::Python => Caller::Python,
            Language::Kotlin => Caller::Kotlin,
            Language::Node | Language::ReactNative => Caller::JavaScript,
            Language::Web => Caller::JavaScript,
        }
    }
}

#[derive(Args)]
pub struct Task {
    /// A proven crate, or the folder of a library of several, which has a library.toml
    #[arg(value_name = "CRATE", num_args = 1..)]
    programs: Vec<String>,
    /// What to write bindings for
    #[arg(long, value_delimiter = ',')]
    lang: Vec<Language>,
    /// Write all of it there, instead of what is Rattle to rattle/ and the rest to .tmp/ffi/CRATE
    #[arg(long, value_name = "FOLDER")]
    out: Option<PathBuf>,
    /// Also write what the crate exports now to its api.json, against which each later run compares it. This refuses a change
    /// that breaks a caller of what that file has
    #[arg(long)]
    lock: bool,
    /// Let it break them
    #[arg(long, requires = "lock")]
    breaking: bool,
}

pub fn run(task: Task) -> Result<()> {
    if task.programs.first().is_some_and(|it| it == "pack") {
        let [_, program] = task.programs.as_slice() else {
            bail!("snek ffi pack CRATE");
        };
        return pack::run(program, task.lang, task.out);
    }
    let [program] = task.programs.as_slice() else {
        bail!("snek ffi CRATE --lang LANGUAGE");
    };
    if task.lang.is_empty() {
        bail!("snek ffi {program} needs --lang");
    }
    if task.lang.iter().any(|it| matches!(it, Language::Web)) {
        bail!("web is packed by `snek ffi pack`; use `snek ffi pack {program} --lang web`");
    }
    let repo = Repo::find()?;
    let several = repo.root.join(program);
    let is_several = several.join(snek_ffi::MANIFEST).exists();
    let manifest = repo.manifest()?;
    let folder = match (is_several, manifest.folder(program)) {
        (true, Ok(_)) => bail!("both a crate and a library are called {program}"),
        (true, Err(_)) => several,
        (false, it) => repo.folder(it?),
    };
    // Git has the C functions, as `snek prove` needs them there.
    let glue = match &task.out {
        Some(out) => out.join(&repo.crates_dir),
        None => repo.root.join(&repo.crates_dir),
    };
    let out = (task.out).unwrap_or_else(|| repo.root.join(".tmp/ffi").join(program));
    let lock = folder.join(snek_ffi::lock::FILE);
    // A crate for Python or JavaScript alone need not be representable by value in C. A lock always describes C.
    let locked = (task.lock || lock.exists()).then_some(Caller::C);
    let callers = task
        .lang
        .iter()
        .filter(|it| !matches!(it, Language::Web))
        .map(|it| it.caller())
        .chain(locked);
    let mut libraries = BTreeMap::new();
    for caller in callers.collect::<BTreeSet<_>>() {
        let library = snek_ffi::read(&folder, caller).map_err(|it| anyhow!(it))?;
        libraries.insert(caller, library);
    }
    let read = |caller| libraries.get(&caller).context("a library that wasn't read");
    if let Some(library) = libraries.get(&Caller::C)
        && !task.breaking
    {
        check(&lock, library)?;
    }
    for lang in task.lang {
        let library = read(lang.caller())?;
        match lang {
            Language::C => {
                write(&out, snek_ffi::files(library))?;
                let names = names(&repo, &manifest, library)?;
                let files = snek_ffi::crossing(library, &names).map_err(|it| anyhow!(it))?;
                forget(&glue, &snek_ffi::rattle::crate_of(&library.name), &files)?;
                write(&glue, Ok(files))?;
            }
            Language::Cpp => {
                write(&out, snek_ffi::files(library))?;
                write(&out, snek_ffi::cpp::files(library))?;
            }
            Language::Go => {
                write(&out, snek_ffi::files(library))?;
                write(&out, snek_ffi::go::files(library))?;
            }
            Language::Swift => {
                let swift = snek_ffi::swift::files(library).map_err(|it| anyhow!(it))?;
                write(&out, snek_ffi::files(library))?;
                write(&out, Ok(swift))?;
            }
            Language::Python => {
                let names = names(&repo, &manifest, library)?;
                let files = snek_ffi::python::crossing(library, &names);
                let files = files.map_err(|it| anyhow!(it))?;
                write(&out.join("python"), snek_ffi::python::files(library))?;
                let own = snek_ffi::rattle::python::crate_of(&library.name);
                forget(&glue, &own, &files)?;
                write(&glue, Ok(files))?;
            }
            Language::Kotlin => {
                if is_several {
                    for (folder, entry) in manifest.entries() {
                        if entry.ffi.as_ref().is_some_and(|ffi| ffi.poll.is_some())
                            && library
                                .api
                                .crates
                                .iter()
                                .any(|name| name == name_of(folder))
                        {
                            bail!("Kotlin poll pair in {folder} needs a standalone binding");
                        }
                    }
                }
                let kotlin = snek_ffi::kotlin::files(library).map_err(|it| anyhow!(it))?;
                let names = names(&repo, &manifest, library)?;
                let files =
                    snek_ffi::kotlin::crossing(library, &names).map_err(|it| anyhow!(it))?;
                write(&out, Ok(kotlin))?;
                let own = snek_ffi::kotlin::crate_of(&library.name);
                forget(&glue, &own, &files)?;
                write(&glue, Ok(files))?;
            }
            Language::Node | Language::ReactNative => {
                let names = names(&repo, &manifest, library)?;
                let files = snek_ffi::native::crossing(library, &names);
                let files = files.map_err(|it| anyhow!(it))?;
                match lang {
                    Language::ReactNative => write(
                        &out.join("react-native"),
                        snek_ffi::native::react::files(library),
                    )?,
                    _ => write(&out.join("node"), snek_ffi::native::node(library))?,
                }
                let own = snek_ffi::rattle::node::crate_of(&library.name);
                forget(&glue, &own, &files)?;
                write(&glue, Ok(files))?;
            }
            Language::Web => bail!("web is packed by `snek ffi pack`"),
        }
    }
    // Last, so that a run that fails leaves it as it was.
    if task.lock {
        let text = read(Caller::C)?.lock().text().map_err(|it| anyhow!(it))?;
        fs::write(&lock, text).with_context(|| lock.display().to_string())?;
        println!("wrote {}", lock.display());
    }
    Ok(())
}

/// How another crate names what these have, and those below them.
fn names(repo: &Repo, manifest: &Manifest, library: &Library) -> Result<Names> {
    let mut names = Names::default();
    let mut folders = BTreeSet::new();
    for name in &library.api.crates {
        let chain = manifest.chain(manifest.folder(name)?);
        folders.extend(chain.with_context(|| format!("no crate is named {name}"))?);
    }
    let brought = tempfile::tempdir()?;
    for it in folders {
        let folder = match manifest.is_brought(&it) {
            true => bundle::unpack_crate(&it, brought.path())?,
            false => repo.folder(&it),
        };
        let added = names.add(name_of(&it), &folder);
        added.map_err(|it| anyhow!(it))?;
    }
    Ok(names)
}

/// Deletes the proofs that an earlier run wrote for this crate, if its functions need none now: Rattle refuses one that it didn't ask
/// for.
fn forget(glue: &Path, name: &str, files: &Files) -> Result<()> {
    let own = format!("{name}/proofs/Invariants.antt");
    let path = glue.join(&own);
    if files.iter().any(|it| it.0 == own) || !path.exists() {
        return Ok(());
    }
    let text = fs::read_to_string(&path).with_context(|| path.display().to_string())?;
    ensure!(
        text.starts_with("-- Written by `snek ffi`."),
        "{} isn't of `snek ffi`, which writes none for these functions: move it away",
        path.display()
    );
    fs::remove_file(&path).with_context(|| path.display().to_string())?;
    println!("deleted {}", path.display());
    Ok(())
}

fn write(out: &Path, files: Result<Files, String>) -> Result<()> {
    for (path, text) in files.map_err(|it| anyhow!(it))? {
        let path = out.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, text).with_context(|| path.display().to_string())?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

/// Compares the library with the lock that Git has of it, if any.
fn check(path: &Path, library: &Library) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let old = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    let old = Lock::read(&old).map_err(|it| anyhow!(it))?;
    let breaks = old.breaks(&library.lock()).map_err(|it| anyhow!(it))?;
    ensure!(
        breaks.is_empty(),
        "this breaks callers of what {} has. Run it with --lock --breaking if it has to:\n{}",
        path.display(),
        breaks.join("\n")
    );
    Ok(())
}
