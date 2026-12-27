//! Tested release planning and manifest bumping for snek workspaces.
#![allow(dead_code, unused_imports, unused_mut, unexpected_cfgs)]
mod api;
mod archive;
mod bump;
mod detect;
mod external;
mod git;
mod grouping;
mod index;
mod plan;
mod rustdoc;
mod solve;
mod surface;
mod toolchain;
mod workspace;
use anyhow::{Context, Result, bail};
use std::path::PathBuf;
pub fn run(args: &[String]) -> Result<()> {
    let mut args = args.iter();
    let command = args
        .next()
        .map(String::as_str)
        .context("snek release needs plan or bump")?;
    let mut json = false;
    let mut manifest = None;
    let mut location = String::from(index::CRATES_IO);
    let mut check = command == "plan";
    let mut max = None;
    let mut candidate = None;
    let mut package = None;
    let mut changed = None;
    let mut unit = None;
    while let Some(arg) = args.next() {
        match (command, arg.as_str()) {
            ("plan" | "bump", "--json") => json = true,
            ("plan", "--no-check") => check = false,
            ("plan", "--max") => {
                max = Some(
                    args.next()
                        .context("--max takes a level")?
                        .parse::<workspace::Ceiling>()?,
                )
            }
            ("plan", "--candidate") => {
                candidate = Some(
                    args.next()
                        .context("--candidate takes a revision")?
                        .to_owned(),
                )
            }
            ("plan", "--package") => {
                package = Some(args.next().context("--package takes a name")?.to_owned())
            }
            ("plan", "--changed") => {
                changed = Some(
                    args.next()
                        .context("--changed takes a revision")?
                        .to_owned(),
                )
            }
            ("bump", "--unit") => {
                unit = Some(args.next().context("--unit takes a slug")?.to_owned())
            }
            (_, "--manifest-path") => {
                manifest = Some(PathBuf::from(
                    args.next().context("--manifest-path takes a path")?,
                ))
            }
            (_, "--index") => {
                location = args
                    .next()
                    .context("--index takes a URL or directory")?
                    .to_owned()
            }
            (_, other) => bail!("unknown argument {other} to snek release {command}"),
        }
    }
    let index = index::Index::new(&location)?;
    let plan = match command {
        "plan" => {
            let rev = candidate.as_deref().or(changed.as_deref());
            let mut p = match rev {
                Some(r) => plan::candidate(manifest.as_deref(), &index, r)?,
                None => plan::plan(manifest.as_deref(), &index)?,
            };
            if let Some(name) = package {
                p.crates.retain(|c| c.name == name);
            }
            p
        }
        "bump" => bump::bump(manifest.as_deref(), &index, unit.as_deref())?,
        _ => bail!("unknown release command {command}"),
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&plan)?)
    } else {
        print!("{}", plan.summary())
    };
    if command == "plan" {
        plan.check(check, max)?
    };
    Ok(())
}
