//! Compile an app's crates together, with one copy of the standard library.

use crate::repo::Repo;
use anyhow::{Result, anyhow, ensure};
use clap::Args;
use mir2wasmgc::Source;
use rattle_ir::pkg::Package;
use rattle_lower::library::{Library, MANIFEST};
use std::path::PathBuf;

#[cfg(test)]
mod test;

#[derive(Args)]
pub struct Task {
    /// Crates whose values can pass between them without copying, or the one folder of a library of several, whose library.toml says
    /// what each exports
    #[arg(required = true, value_name = "CRATE")]
    crates: Vec<String>,
    /// Include interpreter harnesses and cases modules for replay
    #[arg(long)]
    include_tests: bool,
    /// Print a JSON array of export parameters copied from linear memory to GC
    #[arg(long)]
    copy_report: bool,
    /// Reject any such copy before writing the package
    #[arg(long)]
    fail_on_copy: bool,
    /// Destination for index.wasm, index.json, index.mjs, shared.mjs, index.d.ts and index.d.mts
    #[arg(long, value_name = "FOLDER", default_value = ".tmp/js")]
    out: PathBuf,
}

pub fn run(task: Task) -> Result<()> {
    let repo = Repo::find()?;
    let manifest = repo.manifest()?;
    let mut sources = Vec::new();
    let library = |it: &&String| repo.root.join(it).join(MANIFEST).exists();
    if let Some(name) = task.crates.iter().find(library) {
        ensure!(
            task.crates.len() == 1 && !task.include_tests,
            "{name} is a library, so it has to be alone and without --include-tests"
        );
        sources = library_sources(Library::read(&repo.root.join(name)).map_err(|it| anyhow!(it))?);
    }
    for name in task.crates.iter().filter(|it| !library(it)) {
        let path = repo.folder(manifest.folder(name)?);
        sources.push(Source::read_web(&path, task.include_tests).map_err(|it| anyhow!(it))?);
    }
    let module = mir2wasmgc::web(sources).map_err(|it| anyhow!(it))?;
    if task.copy_report {
        println!("{}", serde_json::to_string(&module.copies)?);
    }
    if task.fail_on_copy
        && let Some(copy) = module.copies.first()
    {
        anyhow::bail!(
            "host-to-GC copy in {} parameter {} ({}), see --copy-report",
            copy.export,
            copy.parameter,
            copy.ty
        );
    }
    module.write(&task.out).map_err(|it| anyhow!(it))
}

/// One for each crate that the library lists, with what it exports of that. JavaScript has each below its crate's name, not its
/// module's, as in Node's package.
fn library_sources(library: Library) -> Vec<Source> {
    let package = Package {
        program: library.program,
        interface: library.interface,
    };
    let modules = library.modules.into_iter();
    let modules = modules.filter(|it| !it.exports.is_empty());
    modules
        .map(|it| Source {
            name: it.of,
            package: package.clone(),
            exports: it.exports,
        })
        .collect()
}
