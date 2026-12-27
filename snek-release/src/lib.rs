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
use anyhow::{Context, Result, bail, ensure};
pub use rustdoc::{CAP_LINTS, cap_lints};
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
            let mut p = match candidate.as_deref() {
                Some(r) => plan::candidate(manifest.as_deref(), &index, r)?,
                None => plan::plan(manifest.as_deref(), &index)?,
            };
            if let Some(rev) = changed.as_deref() {
                let workspace = workspace::Workspace::load(manifest.as_deref())?;
                let output = std::process::Command::new("git")
                    .current_dir(&workspace.root)
                    .args(["diff", "--name-only", rev])
                    .output()
                    .context("listing changes for --changed")?;
                if !output.status.success() {
                    bail!(
                        "git diff {rev} failed: {}",
                        String::from_utf8_lossy(&output.stderr)
                    );
                }
                let files = String::from_utf8(output.stdout)?;
                let git_root = crate::workspace::canonicalize(
                    String::from_utf8(
                        std::process::Command::new("git")
                            .current_dir(&workspace.root)
                            .args(["rev-parse", "--show-toplevel"])
                            .output()?
                            .stdout,
                    )?
                    .trim(),
                )?;
                let root_changed = files.lines().any(|file| {
                    let path = PathBuf::from(file);
                    path == PathBuf::from("Cargo.toml") || path == PathBuf::from("Cargo.lock")
                });
                let selected: Vec<String> = workspace
                    .crates
                    .iter()
                    .filter(|c| {
                        if root_changed {
                            return true;
                        }
                        let relative = c.dir.strip_prefix(&git_root).unwrap_or(&c.dir);
                        files
                            .lines()
                            .any(|file| PathBuf::from(file).starts_with(relative))
                    })
                    .map(|c| c.name.clone())
                    .collect();
                ensure!(
                    !selected.is_empty(),
                    "--changed {rev} did not touch a workspace crate"
                );
                scope_plan(&mut p, &workspace, &selected)?;
            }
            if let Some(name) = package {
                let workspace = workspace::Workspace::load(manifest.as_deref())?;
                ensure!(workspace.get(&name).is_some(), "unknown package {name}");
                scope_plan(&mut p, &workspace, &[name])?;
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

fn scope_plan(
    plan: &mut plan::Plan,
    workspace: &workspace::Workspace,
    selected: &[String],
) -> Result<()> {
    let mut keep: std::collections::BTreeSet<String> = selected.iter().cloned().collect();
    let mut changed = true;
    while changed {
        changed = false;
        for krate in &workspace.crates {
            if krate.deps.iter().any(|d| keep.contains(&d.package))
                && keep.insert(krate.name.clone())
            {
                changed = true;
            }
        }
    }
    plan.crates.retain(|c| keep.contains(&c.name));
    plan.units
        .retain(|u| u.crates.iter().any(|c| keep.contains(&c.name)));
    plan.blocked.retain(|b| keep.contains(&b.name));
    Ok(())
}
