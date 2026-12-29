//! Checks what `mir2llvm` writes for the crates of `coverage.toml`, for x86-64 Linux and for wasm32. The file has to list each function that
//! isn't validated:
//! `nix develop .#tv --command cargo run -p mir2llvm-tv -- [--report FILE] [--dump-smt FOLDER] [CRATE]...`
//!
//! `--report` writes a line for each function that is fine, and one for each thing that is wrong with another: what it is, the crate,
//! the target, LLVM's name, MIR's path, why, where, and its file in the folder of `--dump-smt`, with tabs between them. `--dump-smt` writes each
//! goal that isn't proved to a file of its own for `z3` or `bitwuzla`.

use mir2llvm::Target;
use mir2llvm_tv::subject::Subject;
use mir2llvm_tv::verdict::{self, Kind, Verdict};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;

const COVERAGE: &str = "mir2llvm-tv/coverage.toml";
/// How long each solver has for a goal. All that it has to settle take milliseconds.
const SECONDS: u64 = 20;

/// What the list says of a crate, or of a file of MIR, for one target.
struct Entry {
    path: String,
    target: Target,
    /// Only for a file.
    exports: Vec<String>,
    /// Exports that `mir2llvm` refuses.
    untranslated: Vec<String>,
    /// MIR's paths by what they are, if that isn't validated.
    others: BTreeSet<(Kind, String)>,
    mode: Mode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Plain,
    C,
    Web,
}

impl Entry {
    fn name(&self) -> String {
        format!("{} for {}", self.path, self.target.name())
    }

    fn read(path: &str, target: Target, own: &toml::Table) -> Result<Entry> {
        let mut entry = Entry {
            path: path.into(),
            target,
            exports: Vec::new(),
            untranslated: Vec::new(),
            others: BTreeSet::new(),
            mode: if own
                .get("web")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false)
            {
                Mode::Web
            } else if own.get("c").and_then(toml::Value::as_bool).unwrap_or(false) {
                Mode::C
            } else {
                Mode::Plain
            },
        };
        for (key, names) in own {
            if key == "web" || key == "c" {
                if names.as_bool() != Some(true) {
                    return Err(format!("{path}: {key} must be true"));
                }
                continue;
            }
            let names: Option<Vec<String>> = names
                .as_array()
                .and_then(|it| it.iter().map(|it| it.as_str().map(String::from)).collect());
            let names = names.ok_or_else(|| format!("{path}: {key} isn't a list of paths"))?;
            let kind = match key.as_str() {
                "exports" => {
                    entry.exports = names;
                    continue;
                }
                "untranslated" => {
                    entry.untranslated = names;
                    continue;
                }
                "unreached" => Kind::Unreached,
                "refused" => Kind::Refused,
                _ => return Err(format!("{path}: there is no list {key}")),
            };
            entry.others.extend(names.into_iter().map(|it| (kind, it)));
        }
        Ok(entry)
    }
}

/// Each path is checked for both targets, so what the file says nothing of is still found.
fn entries(root: &Path) -> Result<Vec<Entry>> {
    let path = root.join(COVERAGE);
    let text = std::fs::read_to_string(&path).map_err(|it| format!("{path:?}: {it}"))?;
    let all: toml::Table = text.parse().map_err(|it| format!("{path:?}: {it}"))?;
    let mut entries = Vec::new();
    for (path, own) in all {
        let toml::Value::Table(mut own) = own else {
            return Err(format!("{path} is no table"));
        };
        let mut wasm = match own.remove("wasm32") {
            None => toml::Table::new(),
            Some(toml::Value::Table(it)) => it,
            Some(_) => return Err(format!("{path}: wasm32 is no table")),
        };
        if let Some(marker) = own.get("web").or_else(|| own.get("c")) {
            wasm.insert(
                if own.contains_key("web") { "web" } else { "c" }.into(),
                marker.clone(),
            );
        }
        // A file has the same for each.
        if let Some(it) = own.get("exports")
            && wasm.insert("exports".into(), it.clone()).is_some()
        {
            return Err(format!("{path}: wasm32 has the same exports"));
        }
        let x64 = Entry::read(&path, Target::LinuxX64, &own)?;
        let wasm_entry = Entry::read(&path, Target::Wasm32, &wasm)?;
        let is_web = own
            .get("web")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false);
        let is_c = own.get("c").and_then(toml::Value::as_bool).unwrap_or(false);
        if is_web {
            // Web packages still retain the ordinary native and wasm32 MIR
            // coverage.  The web shell is an additional subject over the same
            // wasm32 package, rather than a replacement for it.
            let mut plain = own.clone();
            plain.remove("web");
            let mut plain_wasm = wasm.clone();
            plain_wasm.remove("web");
            entries.push(Entry::read(&path, Target::LinuxX64, &plain)?);
            entries.push(Entry::read(&path, Target::Wasm32, &plain_wasm)?);
            entries.push(wasm_entry);
        } else {
            entries.push(x64);
            if !is_c {
                entries.push(wasm_entry);
            }
        }
    }
    Ok(entries)
}

/// Whether all that isn't validated is on the list, and nothing else is.
fn compare(entry: &Entry, verdicts: &[Verdict], has_files: bool) -> bool {
    let mut is_fine = true;
    let mut found = BTreeSet::new();
    let mut counts: BTreeMap<Kind, usize> = BTreeMap::new();
    for it in verdicts {
        *counts.entry(it.kind).or_default() += 1;
        if it.kind == Kind::Validated {
            continue;
        }
        let key = (it.kind, it.path.clone());
        if !entry.others.contains(&key) {
            is_fine = false;
            println!("  {:?}: {} {}", it.kind, it.name, it.path);
            for it in &it.findings {
                println!("    {:?}: {}", it.kind, it.why);
                if let Some(place) = &it.place {
                    println!("      at {place}");
                }
                if let Some(goal) = it.goal.as_ref().filter(|_| has_files) {
                    println!("      in {}", goal.file());
                }
            }
        }
        found.insert(key);
    }
    for (kind, path) in entry.others.difference(&found) {
        is_fine = false;
        println!("  no longer {kind:?}, so take it off the list: {path}");
    }
    let counts: Vec<String> = counts
        .iter()
        .map(|(kind, count)| format!("{count} {kind:?}"))
        .collect();
    println!("{}: {}", entry.name(), counts.join(", ").to_lowercase());
    is_fine
}

/// The lines of the report for a function.
fn rows(entry: &Entry, verdict: &Verdict, has_files: bool) -> String {
    let row = |kind: Kind, why: &str, place: &str, file: &str| {
        let kind = format!("{kind:?}").to_lowercase();
        // A solver's own words may have several lines.
        let why = why.split_whitespace().collect::<Vec<_>>().join(" ");
        let (name, path) = (&verdict.name, &verdict.path);
        format!(
            "{kind}\t{}\t{}\t{name}\t{path}\t{why}\t{place}\t{file}\n",
            entry.path,
            entry.target.name()
        )
    };
    if verdict.findings.is_empty() {
        return row(verdict.kind, "", "", "");
    }
    let rows = verdict.findings.iter().map(|it| {
        let place = it
            .place
            .as_ref()
            .map_or_else(String::new, |it| it.to_string());
        let goal = it.goal.as_ref().filter(|_| has_files);
        row(
            it.kind,
            &it.why,
            &place,
            &goal.map_or_else(String::new, |it| it.file()),
        )
    });
    rows.collect()
}

fn run() -> Result<bool> {
    let root = std::env::current_dir().map_err(|it| it.to_string())?;
    let root = root.ancestors().find(|it| it.join(COVERAGE).exists());
    let root = root.ok_or_else(|| format!("no folder above this has {COVERAGE}"))?;
    let (mut report, mut folder, mut wanted) = (None, None, BTreeSet::new());
    let mut arguments = std::env::args().skip(1);
    while let Some(it) = arguments.next() {
        match it.as_str() {
            "--report" => {
                report = Some(PathBuf::from(
                    arguments.next().ok_or("--report needs a file")?,
                ));
            }
            "--dump-smt" => {
                let it = arguments.next().ok_or("--dump-smt needs a folder")?;
                let it = PathBuf::from(it);
                // Files of an earlier run would look like this one's.
                if std::fs::read_dir(&it).is_ok_and(|mut it| it.next().is_some()) {
                    return Err(format!(
                        "--dump-smt needs a new or an empty folder, not {it:?}"
                    ));
                }
                folder = Some(it);
            }
            _ => _ = wanted.insert(it),
        }
    }
    let mut entries = entries(root)?;
    if let Some(it) = wanted
        .iter()
        .find(|it| !entries.iter().any(|own| own.path == **it))
    {
        return Err(format!("{COVERAGE} has no {it}"));
    }
    entries.retain(|it| wanted.is_empty() || wanted.contains(&it.path));
    let start = Instant::now();
    let walk = |entry: &Entry| {
        let path = root.join(&entry.path);
        let subject = match path.is_dir() {
            true => match entry.mode {
                Mode::Web => {
                    Subject::of_web_crate_exports(&path, &entry.untranslated, &entry.exports)?
                }
                Mode::Plain | Mode::C => {
                    Subject::of_crate(&path, entry.target, &entry.untranslated)?
                }
            },
            false => Subject::of_file(&path, entry.target, entry.exports.clone())?,
        };
        subject.walk()
    };
    let walked: Vec<Result<_>> = std::thread::scope(|scope| {
        let threads: Vec<_> = entries.iter().map(|it| scope.spawn(|| walk(it))).collect();
        let ends = threads.into_iter().map(|it| it.join());
        ends.map(|it| it.unwrap_or_else(|_| Err("a check panicked".into())))
            .collect()
    });
    let mut reports = Vec::new();
    for (entry, it) in entries.iter().zip(walked) {
        reports.push(it.map_err(|why| format!("{}: {why}", entry.name()))?);
    }
    let walked = start.elapsed();
    let (verdicts, work) = verdict::settle(&reports, SECONDS)?;
    let mut is_fine = true;
    let mut text = String::new();
    for (entry, own) in entries.iter().zip(&verdicts) {
        is_fine &= compare(entry, own, folder.is_some());
        text.extend(own.iter().map(|it| rows(entry, it, folder.is_some())));
    }
    if let Some(folder) = folder {
        let count = verdict::dump(&folder, &verdicts)?;
        println!("{count} goals that aren't proved, in {}", folder.display());
    }
    println!(
        "{} goals, {} of them different, in {walked:.1?} and {:.1?} for the solvers",
        work.goals,
        work.questions,
        start.elapsed() - walked
    );
    if let Some(path) = report {
        std::fs::write(&path, text).map_err(|it| format!("{path:?}: {it}"))?;
    }
    Ok(is_fine)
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
