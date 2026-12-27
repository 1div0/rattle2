//! The `snek status` command.

use super::super::*;

pub(crate) fn run(chosen: Chosen, target: Option<Target>) -> Result<ExitCode> {
    if !can_host() {
        elsewhere::status(&chosen, target)?;
        return Ok(ExitCode::SUCCESS);
    }
    let repo = Repo::find()?;
    let pins = Repo::pins(repo.manifest()?.root(), &caches()?)?;
    if !can_prove()
        && (!toolchain::is_here(&pins)
            || ensure_host_compiler_arch(&pins.stdlib.join("rattle")).is_err())
    {
        elsewhere::status(&chosen, target)?;
        return Ok(ExitCode::SUCCESS);
    }
    let host = match Host::with(repo, Policy::OnlyLook) {
        Ok(host) => host,
        Err(error) => return Err(error),
    };
    let (lines, folders) = host.standings(&chosen.crates, target)?;
    let text = if chosen.json {
        json(&lines)?
    } else {
        report::ledger(&lines, &folders)
    };
    println!("{}", text.trim_end());
    Ok(ExitCode::SUCCESS)
}
