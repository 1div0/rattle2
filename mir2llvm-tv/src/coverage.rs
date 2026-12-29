//! Shared coverage gate for the repository fixtures and `snek tv`. Walk all
//! selected modules before asking the solvers, so they share identical goals.

use crate::subject::Subject;
use crate::verdict::{self, Kind, Verdict};
use mir2llvm::Target;
use rattle_ir::pkg::Package;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::path::Path;
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;

pub const TARGETS: [Target; 2] = [Target::LinuxX64, Target::Wasm32];
pub const SECONDS: u64 = 20;

/// What the list says of a crate, or of a file of MIR, for one target.
pub struct Entry {
    pub path: String,
    target: Target,
    /// Only for a file.
    exports: Vec<String>,
    /// Exports that `mir2llvm` refuses.
    untranslated: Vec<String>,
    /// MIR's paths by what they are, if that isn't validated.
    others: BTreeSet<(Kind, String)>,
}

impl Entry {
    fn name(&self) -> String {
        format!("{} for {}", self.path, self.target.name())
    }

    fn new(path: &str, target: Target) -> Entry {
        Entry {
            path: path.into(),
            target,
            exports: Vec::new(),
            untranslated: Vec::new(),
            others: BTreeSet::new(),
        }
    }

    fn read(path: &str, target: Target, own: &toml::Table) -> Result<Entry> {
        let mut entry = Self::new(path, target);
        for (key, names) in own {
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

/// The manifest's top level is for linux-x64. Other targets have independent
/// lists, empty unless specified. Only handwritten MIR has explicit exports.
fn entries(file: &Path, targets: &[Target]) -> Result<Vec<Entry>> {
    let text = std::fs::read_to_string(file).map_err(|it| format!("{file:?}: {it}"))?;
    let all: toml::Table = text.parse().map_err(|it| format!("{file:?}: {it}"))?;
    let mut entries = Vec::new();
    for (path, own) in all {
        let toml::Value::Table(mut own) = own else {
            return Err(format!("{path} is no table"));
        };
        let mut other = |target: Target| {
            let mut table = match own.remove(target.name()) {
                None => toml::Table::new(),
                Some(toml::Value::Table(it)) => it,
                Some(_) => return Err(format!("{path}: {} is no table", target.name())),
            };
            if table.contains_key("exports") {
                return Err(format!("{path}: all targets have the same exports"));
            }
            if let Some(exports) = own.get("exports") {
                table.insert("exports".into(), exports.clone());
            }
            Entry::read(&path, target, &table)
        };
        let arm = other(Target::LinuxArm64)?;
        let wasm = other(Target::Wasm32)?;
        let x64 = Entry::read(&path, Target::LinuxX64, &own)?;
        entries.extend(
            [x64, arm, wasm]
                .into_iter()
                .filter(|it| targets.contains(&it.target)),
        );
    }
    Ok(entries)
}

/// Whether all that isn't validated is on the list, and nothing else is.
fn compare(entry: &Entry, verdicts: &[Verdict], has_files: bool, listed: bool) -> bool {
    let mut is_fine = true;
    let mut found = BTreeSet::new();
    let mut counts = BTreeMap::from([
        (Kind::Validated, 0usize),
        (Kind::Unreached, 0),
        (Kind::Refused, 0),
        (Kind::Timeout, 0),
        (Kind::Failed, 0),
    ]);
    for it in verdicts {
        *counts.entry(it.kind).or_default() += 1;
        if it.kind == Kind::Validated || !listed && it.kind == Kind::Unreached {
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
    println!(
        "{}: {}, {} untranslated",
        entry.name(),
        counts.join(", ").to_lowercase(),
        entry.untranslated.len()
    );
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

/// Inputs shared by a single invocation. Paths in the coverage file are relative
/// to the repository root. Output paths are relative to the caller.
pub struct Run<'a> {
    pub root: &'a Path,
    pub targets: &'a [Target],
    pub coverage: Option<&'a Path>,
    pub report: Option<&'a Path>,
    pub dump_smt: Option<&'a Path>,
    pub seconds: u64,
    pub walk_jobs: usize,
    /// Explicit job count only. Without one the solver race uses its own defaults.
    pub solver_jobs: Option<NonZeroUsize>,
}

impl Run<'_> {
    pub fn select(&self, wanted: &BTreeSet<String>) -> Result<Vec<Entry>> {
        let mut selected = Vec::new();
        if let Some(file) = self.coverage {
            selected = entries(file, self.targets)?;
            for path in wanted {
                if !selected.iter().any(|it| &it.path == path) {
                    return Err(format!("{} has no {path}", file.display()));
                }
            }
            selected.retain(|it| wanted.is_empty() || wanted.contains(&it.path));
        } else {
            for path in wanted {
                for &target in self.targets {
                    selected.push(Entry::new(path, target));
                }
            }
        }
        Ok(selected)
    }

    /// Checks the selected modules. The caller resolves the hash-checked package of each crate.
    pub fn check(
        &self,
        entries: &[Entry],
        package: impl Fn(&str) -> Result<Package> + Sync,
    ) -> Result<bool> {
        if entries.is_empty() {
            return Err("no crates or MIR files to validate".into());
        }
        // Files of an earlier run would look like this one's.
        if let Some(folder) = self.dump_smt
            && std::fs::read_dir(folder).is_ok_and(|mut it| it.next().is_some())
        {
            return Err(format!(
                "--dump-smt needs a new or an empty folder, not {folder:?}"
            ));
        }
        let start = Instant::now();
        let walk = |entry: &Entry| {
            let path = self.root.join(&entry.path);
            let subject = if path.is_dir() {
                if !entry.exports.is_empty() {
                    return Err("only MIR files may set exports in the coverage manifest".into());
                }
                Subject::of_crate(
                    &path,
                    package(&entry.path)?,
                    entry.target,
                    &entry.untranslated,
                )?
            } else {
                if entry.exports.is_empty() || !entry.untranslated.is_empty() {
                    return Err(format!(
                        "{} needs a crate directory or a MIR file with exports",
                        path.display()
                    ));
                }
                Subject::of_file(&path, entry.target, entry.exports.clone())?
            };
            subject.walk()
        };
        let mut reports = Vec::new();
        for chunk in entries.chunks(self.walk_jobs.max(1)) {
            std::thread::scope(|scope| {
                let threads: Vec<_> = chunk.iter().map(|it| scope.spawn(|| walk(it))).collect();
                for (entry, thread) in chunk.iter().zip(threads) {
                    let result = thread
                        .join()
                        .unwrap_or_else(|_| Err("a check panicked".into()));
                    reports.push(result.map_err(|why| format!("{}: {why}", entry.name()))?);
                }
                Ok::<_, String>(())
            })?;
        }
        let walked = start.elapsed();
        let (verdicts, work) = verdict::settle(&reports, self.seconds, self.solver_jobs)?;
        let solved = start.elapsed() - walked;
        let mut is_fine = true;
        let mut text = String::new();
        for (entry, own) in entries.iter().zip(&verdicts) {
            is_fine &= compare(entry, own, self.dump_smt.is_some(), self.coverage.is_some());
            if self.report.is_some() {
                text.extend(
                    own.iter()
                        .map(|it| rows(entry, it, self.dump_smt.is_some())),
                );
            }
        }
        if let Some(folder) = self.dump_smt {
            let count = verdict::dump(folder, &verdicts)?;
            println!("{count} goals that aren't proved, in {}", folder.display());
        }
        println!(
            "{} goals, {} of them different, in {walked:.1?} and {solved:.1?} for the solvers",
            work.goals, work.questions,
        );
        if let Some(path) = self.report {
            std::fs::write(path, text).map_err(|it| format!("{path:?}: {it}"))?;
        }
        Ok(is_fine)
    }
}
