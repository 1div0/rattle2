//! Writes a whole crate's Rust from the `[rs]` of its `snek.toml`.

use crate::emit::Goal;
use crate::modules::Module;
use crate::{DOC_LINTS, LINTS, runtime};
use rattle_ir::modules;
use rattle_ir::pkg::Package;
use rattle_ir::proof::{self, HASH, read};
use rattle_lower::library::Library;
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[cfg(test)]
mod test;

type Result<T> = std::result::Result<T, String>;

use rattle_lower::library::config::{of, rattle, root};

const CARGO: &str = "Cargo.toml";

// These crates are bundled into every `snek` executable. Downstream
// repositories need not check out their source folders, but they remain part
// of the dependency closure that the active settings digest commits to.
const BUNDLED_CRATES: &[&str] = &[
    "cpython",
    "cpython_glue",
    "cpython_raw",
    "cpython_values",
    "ffi_free",
    "ffi_parked",
    "ffi_runtime",
    "history",
    "jni_raw",
    "napi_raw",
    "napi_values",
    "record",
    "interpret",
    "mirtext",
];

/// What we read of the `Cargo.toml` of a package whose build script calls [`build`].
#[derive(Deserialize)]
struct Cargo {
    package: CargoPackage,
}

#[derive(Deserialize)]
struct CargoPackage {
    #[serde(default)]
    metadata: Metadata,
}

#[derive(Default, Deserialize)]
struct Metadata {
    /// The folder in rattle/ of its crate, if that isn't the package's name.
    rattle: Option<String>,
}

/// Has the build script of a package in this repository write the crate of that name to `OUT_DIR`, whose `lib.rs` the package
/// includes. This build script owns the regular files in that directory, including any left from older translations.
pub fn build() -> ExitCode {
    println!("cargo::rustc-check-cfg=cfg(mir2rs_scalar)");
    println!("cargo::rustc-check-cfg=cfg(mir2rs_test_sets)");
    let variable = |name: &str| std::env::var_os(name).ok_or(format!("Cargo sets no {name}"));
    let run = || -> Result<()> {
        let package = variable("CARGO_PKG_NAME")?;
        let package = package.to_str().ok_or("the package's name isn't UTF-8")?;
        let here = PathBuf::from(variable("CARGO_MANIFEST_DIR")?);
        let folder = find(&here, package)?;
        // It may name the folder.
        println!("cargo::rerun-if-changed={}", here.join(CARGO).display());
        // Its `crates_dir` says where that is.
        let config = root(&here)?.join("snek.toml");
        println!("cargo::rerun-if-changed={}", config.display());
        // Cargo itself runs a build script again when the translator changes.
        for input in ["snek.toml", HASH, "mir/sources.sha256"] {
            println!("cargo::rerun-if-changed={}", folder.join(input).display());
        }
        println!("cargo::rerun-if-changed={}", folder.join("mir").display());
        for part in ["src", "specs", "lemmas", "proofs"] {
            let path = folder.join(part);
            if path.is_dir() {
                println!("cargo::rerun-if-changed={}", path.display());
            }
        }
        proof::committed(&folder)?;
        for input in source_paths(&folder)? {
            println!("cargo::rerun-if-changed={}", input.display());
        }
        // The package isn't one of them: its hash is in `HASH`, and `snek` gives it a new time whenever it is used.
        println!("cargo::rerun-if-env-changed=XDG_CACHE_HOME");
        // The crate's own level, not that of its build script.
        let goal = match variable("OPT_LEVEL")?.to_str() {
            Some("s" | "z") => Goal::Size,
            _ => Goal::Speed,
        };
        let out = PathBuf::from(variable("OUT_DIR")?);
        let names = write_crate(&folder, &out, goal, None)?;
        // Cargo reuses OUT_DIR, and snek checks the entire directory against the translation.
        let failed = |error| format!("can't read {}: {error}", out.display());
        for entry in std::fs::read_dir(&out).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            let name = entry.file_name();
            if entry.file_type().map_err(failed)?.is_file()
                && !names.iter().any(|generated| name == *generated)
            {
                std::fs::remove_file(entry.path())
                    .map_err(|error| format!("can't remove {}: {error}", entry.path().display()))?;
            }
        }
        Ok(())
    };
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The folder of the crate whose Rust is this package, which is in the folder `here`. It has the package's name, or the package
/// says which it is. This reads no other crate: `snek` refuses two for one package.
fn find(here: &Path, package: &str) -> Result<PathBuf> {
    let cargo = here.join(CARGO);
    let own: Cargo =
        toml::from_str(&read(&cargo)?).map_err(|error| format!("{}: {error}", cargo.display()))?;
    let name = own.package.metadata.rattle;
    let folder = rattle(here)?.join(name.as_deref().unwrap_or(package));
    let failed = |error: String| {
        format!(
            "{error}: `package.metadata.rattle` in {} has to name the folder in rattle/ whose [rs] is for `{package}`, if that isn't the package's name",
            cargo.display()
        )
    };
    let rs = of(&folder).map_err(failed)?;
    let rs = rs.ok_or_else(|| failed(format!("{} has no [rs]", folder.display())))?;
    let its = rs.package.as_deref();
    match its.or(folder.file_name().and_then(|it| it.to_str())) {
        Some(it) if it == package => Ok(folder),
        _ => Err(failed(format!(
            "{} is for another package",
            folder.display()
        ))),
    }
}

/// Check every local file named by the proof's source ledger before reading
/// the package. External `COMMIT:path` entries are checked by `snek fetch` or
/// the caller that resolved them. The two bundled build-digest markers are
/// metadata, not filesystem paths.
fn source_paths(folder: &Path) -> Result<Vec<PathBuf>> {
    let path = folder.join("mir/sources.sha256");
    let text = read(&path)?;
    let repository = repository_root(folder)?;
    if text.trim().is_empty() {
        return Err(format!("{} is empty", path.display()));
    }
    verify_settings(folder, &repository, &text)?;
    let mut paths = Vec::new();
    for line in text.lines() {
        let (expected, name) = line
            .split_once("  ")
            .ok_or_else(|| format!("{} has an invalid line `{line}`", path.display()))?;
        if !proof::is_hash(expected) {
            return Err(format!("{} has an invalid hash for {name}", path.display()));
        }
        // `snek.toml` carries the settings digest used by `snek`'s manifest
        // closure, rather than the file's own SHA-256. The two SNEK markers
        // are build-digest metadata for the same reason. They are all watched
        // above, while ordinary local files are verified byte-for-byte here.
        if name == "snek.toml" || name.contains(':') || name.starts_with("SNEK_") {
            continue;
        }
        let file = repository.join(name);
        let bytes = match fs::read(&file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && bundled_path(name) => {
                continue;
            }
            Err(error) => {
                return Err(format!(
                    "can't read {} named by {}: {error}",
                    file.display(),
                    path.display()
                ));
            }
        };
        if proof::hash_of(&bytes) != expected {
            return Err(format!("{name} changed since its MIR was proved"));
        }
        paths.push(file);
    }
    // A ledger can only list files present at proof time. Also check what
    // is on disk now so adding a module or proof invalidates the build.
    let local = local_chain(folder, &repository)?;
    for crate_folder in local {
        let of_program = if crate_folder == folder {
            BTreeSet::new()
        } else {
            program_sources(&crate_folder)?
        };
        for part in ["src", "specs", "lemmas", "proofs"] {
            let dir = crate_folder.join(part);
            if dir.try_exists().map_err(|error| error.to_string())? {
                check_new_sources(&dir, &paths, &of_program)?;
                paths.push(dir);
            }
        }
        paths.push(crate_folder.join("snek.toml"));
    }
    Ok(paths)
}

fn local_chain(folder: &Path, repository: &Path) -> Result<Vec<PathBuf>> {
    let root_text = read(&repository.join("snek.toml"))?;
    let root: toml::Table = toml::from_str(&root_text).map_err(|error| error.to_string())?;
    let crates_root = repository.join(
        root.get("crates_dir")
            .and_then(toml::Value::as_str)
            .unwrap_or("rattle"),
    );
    let crates = crate_paths(&crates_root, repository)?;
    let external = root.get("external").and_then(toml::Value::as_table);
    let names = chain(folder, &crates_root, &crates, external, repository, true)?;
    Ok(names
        .into_iter()
        .filter_map(|name| crates.get(&name).cloned())
        .collect())
}

/// The files of a dependency that only its own program has, which the ledger leaves out as `snek` does.
fn program_sources(folder: &Path) -> Result<BTreeSet<PathBuf>> {
    let mut sources = BTreeMap::new();
    let src = folder.join("src");
    if src.try_exists().map_err(|error| error.to_string())? {
        read_sources(&src, "src", &mut sources)?;
    }
    let of_program = modules::of_program(&sources);
    Ok(of_program.iter().map(|it| folder.join(it)).collect())
}

fn read_sources(dir: &Path, name: &str, found: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
    let failed = |error| format!("can't read {}: {error}", dir.display());
    for entry in fs::read_dir(dir).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let path = entry.path();
        let own = entry.file_name();
        let own = own
            .to_str()
            .ok_or_else(|| format!("{} isn't UTF-8", path.display()))?;
        let name = format!("{name}/{own}");
        if entry.file_type().map_err(failed)?.is_dir() {
            read_sources(&path, &name, found)?;
        } else if name.ends_with(".rt") {
            let bytes = fs::read(&path)
                .map_err(|error| format!("can't read {}: {error}", path.display()))?;
            found.insert(name, bytes);
        }
    }
    Ok(())
}

fn check_new_sources(dir: &Path, listed: &[PathBuf], of_program: &BTreeSet<PathBuf>) -> Result<()> {
    let failed = |error| format!("can't read {}: {error}", dir.display());
    for entry in fs::read_dir(dir).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let path = entry.path();
        if entry.file_type().map_err(failed)?.is_dir() {
            check_new_sources(&path, listed, of_program)?;
        } else if matches!(
            path.extension().and_then(|it| it.to_str()),
            Some("rt" | "antt")
        ) && !listed.contains(&path)
            && !of_program.contains(&path)
        {
            return Err(format!(
                "{} changed since its MIR was proved (unlisted source)",
                path.display()
            ));
        }
    }
    Ok(())
}

fn bundled_path(name: &str) -> bool {
    name.strip_prefix("rattle/")
        .and_then(|it| it.split('/').next())
        .is_some_and(|it| BUNDLED_CRATES.contains(&it))
}

fn repository_root(here: &Path) -> Result<PathBuf> {
    for ancestor in here.ancestors() {
        let path = ancestor.join(CARGO);
        let snek = ancestor.join("snek.toml");
        if !snek.is_file() {
            continue;
        }
        let text = read(&snek)?;
        let table: toml::Table =
            toml::from_str(&text).map_err(|error| format!("{}: {error}", snek.display()))?;
        if table.contains_key("repository") && path.is_file() {
            return Ok(ancestor.to_owned());
        }
    }
    root(here).map(Path::to_owned)
}

fn verify_settings(folder: &Path, repository: &Path, sources: &str) -> Result<()> {
    let Some((expected, name)) = sources.lines().next().and_then(|it| it.split_once("  ")) else {
        return Err("mir/sources.sha256 has no settings digest".into());
    };
    if name != "snek.toml" || !proof::is_hash(expected) {
        return Err("mir/sources.sha256 has no valid settings digest".into());
    }
    let actual = settings_digest(folder, repository)?;
    if actual != expected {
        return Err(format!(
            "snek.toml or its dependency closure changed since the MIR was proved ({expected} != {actual})"
        ));
    }
    Ok(())
}

fn settings_digest(folder: &Path, repository: &Path) -> Result<String> {
    let root_text = read(&repository.join("snek.toml"))?;
    let root: toml::Table = toml::from_str(&root_text).map_err(|error| error.to_string())?;
    let bundled: toml::Table =
        toml::from_str(include_str!("../../snek.toml")).map_err(|error| error.to_string())?;
    let rattle = root
        .get("rattle")
        .and_then(toml::Value::as_table)
        .or_else(|| bundled.get("rattle").and_then(toml::Value::as_table))
        .ok_or("snek.toml has no [rattle]")?;
    let mut parts = Vec::new();
    parts.push(string(rattle, "commit")?);
    let hosts = rattle
        .get("hosts")
        .and_then(toml::Value::as_table)
        .ok_or("snek.toml [rattle] has no hosts")?;
    parts.push(hosts.len().to_string());
    for (host, value) in hosts {
        let value = value.as_table().ok_or("a Rattle host is not a table")?;
        parts.push(host.clone());
        parts.push(string(value, "compiler")?);
        parts.push(string(value, "stdlib")?);
    }
    let crates_root = repository.join(
        root.get("crates_dir")
            .and_then(toml::Value::as_str)
            .unwrap_or("rattle"),
    );
    let crates = crate_paths(&crates_root, repository)?;
    let external = root.get("external").and_then(toml::Value::as_table);
    let chain = chain(folder, &crates_root, &crates, external, repository, true)?;
    let own = relative_crate(folder, &crates_root, repository)?;
    for item in &chain {
        parts.push(item.clone());
        let item_path = crates.get(item);
        let declared = match item_path {
            Some(path) => library_chain(path, &crates_root, &crates, external, repository)?,
            None => vec![item.clone()],
        };
        parts.push(if item == &own {
            chain.join(" ")
        } else {
            declared.join(" ")
        });
        let external_name = item.strip_prefix("external/").unwrap_or(item);
        if let Some(value) = external.and_then(|all| all.get(external_name)) {
            let value = value.as_table().ok_or("an external pin is not a table")?;
            parts.push(format!(
                "{}:{}",
                string(value, "rev")?,
                string(value, "path")?
            ));
        }
    }
    let own_manifest: toml::Table =
        toml::from_str(&read(&folder.join("snek.toml"))?).map_err(|error| error.to_string())?;
    let wanted = own_manifest
        .get("rs")
        .or_else(|| own_manifest.get("c"))
        .or_else(|| own_manifest.get("js"))
        .and_then(toml::Value::as_table);
    if let Some(wanted) = wanted {
        for key in ["exports", "interpreted", "shown"] {
            let values = match wanted.get(key) {
                Some(toml::Value::Array(values)) => values
                    .iter()
                    .filter_map(toml::Value::as_str)
                    .collect::<Vec<_>>(),
                Some(toml::Value::Table(values)) if key == "exports" => {
                    values.keys().map(String::as_str).collect()
                }
                _ => Vec::new(),
            };
            parts.push(values.join(" "));
        }
        if let Some(toml::Value::Array(values)) = wanted.get("calls") {
            parts.extend(
                values
                    .iter()
                    .filter_map(toml::Value::as_str)
                    .map(str::to_owned),
            );
        } else if let Some(value) = wanted.get("calls").and_then(toml::Value::as_str) {
            parts.push(value.to_owned());
        }
    }
    Ok(hash_parts(&parts))
}

fn string(table: &toml::Table, name: &str) -> Result<String> {
    table
        .get(name)
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("missing text `{name}`"))
}

fn crate_paths(root: &Path, repository: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let mut found = BTreeMap::new();
    collect_crates(root, root, repository, &mut found)?;
    Ok(found)
}

fn collect_crates(
    folder: &Path,
    crates_root: &Path,
    repository: &Path,
    found: &mut BTreeMap<String, PathBuf>,
) -> Result<()> {
    if !folder.is_dir() {
        return Ok(());
    }
    if folder.join("snek.toml").is_file() {
        found.insert(
            relative_crate(folder, crates_root, repository)?,
            folder.to_owned(),
        );
    }
    for entry in
        fs::read_dir(folder).map_err(|error| format!("can't read {}: {error}", folder.display()))?
    {
        let entry = entry.map_err(|error| format!("can't read {}: {error}", folder.display()))?;
        if entry
            .file_type()
            .map_err(|error| format!("can't read {}: {error}", entry.path().display()))?
            .is_dir()
        {
            collect_crates(&entry.path(), crates_root, repository, found)?;
        }
    }
    Ok(())
}

fn relative_crate(folder: &Path, crates_root: &Path, repository: &Path) -> Result<String> {
    folder
        .strip_prefix(crates_root)
        .or_else(|_| folder.strip_prefix(repository))
        .map_err(|_| format!("{} isn't below the repository", folder.display()))?
        .to_str()
        .map(|it| it.replace('\\', "/").trim_matches('/').to_owned())
        .ok_or_else(|| format!("{} isn't UTF-8", folder.display()))
}

fn manifest_deps(folder: &Path, include_program: bool) -> Result<Vec<String>> {
    let table: toml::Table =
        toml::from_str(&read(&folder.join("snek.toml"))?).map_err(|error| error.to_string())?;
    let mut deps = table
        .get("deps")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if include_program {
        deps.extend(
            table
                .get("program-deps")
                .and_then(toml::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(toml::Value::as_str)
                .map(str::to_owned),
        );
    }
    Ok(deps)
}

fn chain(
    folder: &Path,
    crates_root: &Path,
    crates: &BTreeMap<String, PathBuf>,
    external: Option<&toml::Table>,
    repository: &Path,
    include_program: bool,
) -> Result<Vec<String>> {
    let mut found = Vec::new();
    walk_chain(
        folder,
        crates_root,
        crates,
        external,
        repository,
        include_program,
        &mut found,
    )?;
    Ok(found)
}

fn walk_chain(
    folder: &Path,
    crates_root: &Path,
    crates: &BTreeMap<String, PathBuf>,
    external: Option<&toml::Table>,
    repository: &Path,
    include_program: bool,
    found: &mut Vec<String>,
) -> Result<()> {
    for dep in manifest_deps(folder, include_program)? {
        if let Some(path) = crates.get(&dep) {
            if !found.contains(&dep) {
                walk_chain(
                    path,
                    crates_root,
                    crates,
                    external,
                    repository,
                    false,
                    found,
                )?;
            }
        } else if external.is_some_and(|all| all.contains_key(&dep)) {
            let dep = format!("external/{dep}");
            if !found.contains(&dep) {
                found.push(dep);
            }
        } else if BUNDLED_CRATES.contains(&dep.as_str()) && !found.contains(&dep) {
            found.push(dep);
        }
    }
    let own = relative_crate(folder, crates_root, repository)?;
    if !found.contains(&own) {
        found.push(own);
    }
    Ok(())
}

fn library_chain(
    folder: &Path,
    crates_root: &Path,
    crates: &BTreeMap<String, PathBuf>,
    external: Option<&toml::Table>,
    repository: &Path,
) -> Result<Vec<String>> {
    chain(folder, crates_root, crates, external, repository, false)
}

fn hash_parts(parts: &[String]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Beside `mir.rs`, where each of its lines is from, as [`crate::Map`] reads it.
pub const MAP: &str = "mir.map";

/// Writes the files of [`generate`] for the crate in this folder, whose package [`proof::package`] has.
/// Leaves other files in `out` alone.
pub fn write(folder: &Path, out: &Path, goal: Goal, exports: Option<&[String]>) -> Result<()> {
    proof::committed(folder)?;
    source_paths(folder)?;
    write_crate(folder, out, goal, exports).map(|_| ())
}

fn write_crate(
    folder: &Path,
    out: &Path,
    goal: Goal,
    exports: Option<&[String]>,
) -> Result<[&'static str; 6]> {
    let files = proof::package(folder).and_then(|it| generate(folder, it, goal, exports));
    let files = files.map_err(|error| format!("{}: {error}", folder.display()))?;
    let names = files.each_ref().map(|(name, _)| *name);
    for (name, text) in files {
        let path = out.join(name);
        std::fs::write(&path, text)
            .map_err(|error| format!("can't write {}: {error}", path.display()))?;
    }
    Ok(names)
}

/// The names and the text of the files that the Rust of this folder's crate has, if this is its package. Safe Rust can call these
/// exports, or those of its `snek.toml`.
pub fn generate(
    folder: &Path,
    package: Package,
    goal: Goal,
    exports: Option<&[String]>,
) -> Result<[(&'static str, String); 6]> {
    files(&Library::of_crate(folder, package, exports)?, goal)
}

/// The names and the text of the files of a library's Rust.
pub fn files(own: &Library, goal: Goal) -> Result<[(&'static str, String); 6]> {
    let unit = own.lower(&[rattle_lower::mono::RuntimeHook::HasKept])?;
    let output = crate::emit::emit(
        &unit,
        &crate::emit::Request {
            interface: &own.interface,
            stand_ins: &own.stand_ins,
            modules: &own.modules,
            entries: &[],
            goal,
        },
    )?;
    let library = "// Written by mir2rs. Don't edit it.\n\
         // Rattle proved the MIR that this is made of, for a 64-bit `core` and `alloc`. mir2rs and rustc are only tested.\n\
         mod api;\nmod mir;\n\
         #[allow(dead_code, improper_ctypes_definitions, unused_imports, unused_macros)]\n\
         mod rt;\n\
         #[allow(dead_code, unused_unsafe)]\n\
         mod simd;\n\npub use api::*;\n"
        .to_owned();
    // Each module has its own.
    let uses = match own.modules[..] {
        [Module { name: None, .. }] => "use crate::mir::{self, *};\nuse crate::rt;\n\n",
        _ => "",
    };
    let api = format!(
        "// Written by mir2rs. Don't edit it.\n{LINTS}{DOC_LINTS}\n{uses}{}\n",
        output.library.trim_end()
    );
    let [(rt, rt_text), (simd, simd_text)] = runtime();
    Ok([
        ("api.rs", api),
        ("lib.rs", library),
        ("mir.rs", crate::module(&output.mir)),
        // The items come last.
        (
            MAP,
            output.map.after(crate::module("").lines().count()).text(),
        ),
        (rt, rt_text),
        (simd, simd_text),
    ])
}
