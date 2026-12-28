//! The `snek fetch` command.

use super::super::*;

pub(crate) fn run(crates: Vec<String>, sources: bool) -> Result<ExitCode> {
    fetch(&crates)?;
    if sources {
        external::resolve(Repo::find()?.manifest()?, &caches()?.join("snek"), &[])?;
    }
    Ok(ExitCode::SUCCESS)
}
