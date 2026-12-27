//! The `snek status` command.

use super::super::*;

pub(crate) fn run(chosen: Chosen, target: Option<Target>) -> Result<ExitCode> {
    if !can_host() {
        elsewhere::status(&chosen, target)?;
        return Ok(ExitCode::SUCCESS);
    }
    let repo = Repo::find()?;
    let host = match Host::with(repo, Policy::OnlyLook) {
        Ok(host) => host,
        Err(error)
            if error.to_string().contains("the pinned Rattle isn't here")
                || error
                    .to_string()
                    .contains("matching hosted compiler bundle") =>
        {
            elsewhere::status(&chosen, target)?;
            return Ok(ExitCode::SUCCESS);
        }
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
