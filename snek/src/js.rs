//! Compile an app's crates together, with one copy of the standard library.

use crate::repo::Repo;
use anyhow::{Result, anyhow};
use clap::Args;
use mir2wasmgc::Source;
use std::path::PathBuf;

#[derive(Args)]
pub struct Task {
    /// Crates whose values can pass between them without copying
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
    for name in &task.crates {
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
