//! Checks what `mir2llvm` writes for the crates of `coverage.toml`, with representative native and wasm32 configurations. The file has to list each function that
//! isn't validated:
//! `nix develop .#tv --command cargo run -p mir2llvm-tv -- [--all-targets] [--report FILE] [--dump-smt FOLDER] [CRATE]...`
//!
//! `--report` writes a line for each function that is fine, and one for each thing that is wrong with another: what it is, the crate,
//! the target, LLVM's name, MIR's path, why, where, and its file in the folder of `--dump-smt`, with tabs between them. `--dump-smt` writes each
//! goal that isn't proved to a file of its own for `z3` or `bitwuzla`.

use mir2llvm_tv::coverage::{Run, SECONDS, TARGETS};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;

const COVERAGE: &str = "mir2llvm-tv/coverage.toml";
const HEAVY: [&str; 3] = [
    "rattle/moq_model",
    "rattle/moq_route",
    "rattle/kuic_connection",
];

fn run() -> Result<bool, String> {
    let root = std::env::current_dir().map_err(|it| it.to_string())?;
    let root = root.ancestors().find(|it| it.join(COVERAGE).exists());
    let root = root.ok_or_else(|| format!("no folder above this has {COVERAGE}"))?;
    let (mut report, mut folder, mut wanted) = (None, None, BTreeSet::new());
    let mut heavy = None;
    let mut all_targets = false;
    let mut arguments = std::env::args().skip(1);
    while let Some(it) = arguments.next() {
        match it.as_str() {
            "--all-targets" => all_targets = true,
            "--fast" | "--heavy" if heavy.is_none() => heavy = Some(it == "--heavy"),
            "--report" => {
                report = Some(PathBuf::from(
                    arguments.next().ok_or("--report needs a file")?,
                ));
            }
            "--dump-smt" => {
                let it = arguments.next().ok_or("--dump-smt needs a folder")?;
                folder = Some(PathBuf::from(it));
            }
            _ => _ = wanted.insert(it),
        }
    }
    let run = Run {
        root,
        targets: if all_targets { &[] } else { &TARGETS },
        coverage: Some(&root.join(COVERAGE)),
        report: report.as_deref(),
        dump_smt: folder.as_deref(),
        seconds: SECONDS,
        walk_jobs: std::thread::available_parallelism().map_or(1, usize::from),
        solver_jobs: None,
    };
    let mut entries = run.select(&wanted)?;
    if let Some(heavy) = heavy {
        if !wanted.is_empty() {
            return Err("choose either a gate or specific paths".into());
        }
        entries.retain(|entry| HEAVY.contains(&entry.path.as_str()) == heavy);
    }
    run.check(&entries, |path| rattle_ir::proof::package(&root.join(path)))
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => {
            eprintln!("error: {why}");
            ExitCode::FAILURE
        }
    }
}
