//! What a web package is made of, and what only the text of a crate still says about it.

use rattle_ir::pkg::Package;
use rattle_ir::proof;
use rattle_ir::types::{Result, Types};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The file with the hash of each source of a proof, by its path from the root of the repository.
const SOURCES: &str = "mir/sources.sha256";

/// The types whose `BITS` is the same number on each target.
const FIXED: [&str; 12] = [
    "u8", "i8", "u16", "i16", "u32", "i32", "u64", "i64", "u128", "i128", "Ipv4Addr", "Ipv6Addr",
];

/// Some proven crates, joined to one program.
#[derive(Clone, Debug)]
pub struct Source {
    pub(super) package: Package,
    /// The paths of the functions that JavaScript calls.
    pub(super) exports: Vec<String>,
    /// Declarative source-path aliases from the crate manifest.
    pub(super) aliases: BTreeMap<String, String>,
}

impl Source {
    /// The crate in this folder, of which JavaScript calls these functions. It reads each `.rt` file of the proof too, as
    /// [`check_text`] says.
    pub fn read(folder: &Path, exports: Vec<String>) -> Result<Source> {
        let all = proof::read(&folder.join(SOURCES))?;
        let folder = std::path::absolute(folder).map_err(|it| it.to_string())?;
        let commits = proof::store()?.with_file_name("git");
        let mut texts = Vec::new();
        for line in all.lines() {
            let (hash, path) = line
                .split_once("  ")
                .ok_or_else(|| format!("{SOURCES} has the line `{line}`"))?;
            if !path.ends_with(".rt") {
                continue;
            }
            let text = proof::read(&place(&folder, &commits, path)?)?;
            if proof::hash_of(text.as_bytes()) != hash {
                return Err(format!("{path} isn't what the proof of its MIR read"));
            }
            texts.push((path.to_string(), text));
        }
        let aliases = rattle_lower::library::config::of(&folder)?
            .map_or_else(BTreeMap::new, |config| config.aliases);
        Source::with_aliases(proof::package(&folder)?, exports, &texts, aliases)
    }

    /// The same from a package and the path and the text of each `.rt` file that it was made of, but the standard library's.
    pub fn new(
        package: Package,
        exports: Vec<String>,
        texts: &[(String, String)],
    ) -> Result<Source> {
        for (path, text) in texts {
            check_text(path, text)?;
        }
        Ok(Source {
            package,
            exports,
            aliases: BTreeMap::new(),
        })
    }

    /// The same as [`Source::new`] with the crate manifest's source-path aliases.
    pub fn with_aliases(
        package: Package,
        exports: Vec<String>,
        texts: &[(String, String)],
        aliases: BTreeMap<String, String>,
    ) -> Result<Source> {
        for (path, text) in texts {
            check_text(path, text)?;
        }
        Ok(Source {
            package,
            exports,
            aliases,
        })
    }

    /// One of several, whose types and functions are then the same ones.
    pub fn join(all: Vec<Source>) -> Result<Source> {
        for it in &all {
            if !Types::new(&it.package.program).has_own_heap() {
                let name = &it.package.interface.name;
                return Err(format!(
                    "no translation for {name}, with an allocator of its own"
                ));
            }
        }
        let mut all = all.into_iter();
        let mut first = all.next().ok_or("no crate for a web package")?;
        for it in all {
            rattle_lower::library::config::merge_aliases(&mut first.aliases, it.aliases)?;
            first.package.program.join(it.package.program)?;
            first.package.interface.join(it.package.interface)?;
            first.exports.extend(it.exports);
        }
        first.exports.sort();
        first.exports.dedup();
        Ok(first)
    }
}

/// The file that a line of `sources.sha256` names: in the repository around this folder, or as `COMMIT:PATH` of another one, which `snek`
/// keeps in `commits`. The caller compares its hash.
pub(super) fn place(folder: &Path, commits: &Path, path: &str) -> Result<PathBuf> {
    if let Some((commit, inside)) = path.split_once(':') {
        let file = commits.join(commit).join(inside);
        return if file.is_file() {
            Ok(file)
        } else {
            Err(format!(
                "this host lacks {path}, of another repository; `snek fetch --sources {}` gets it",
                folder.file_name().unwrap_or_default().display()
            ))
        };
    }
    let mut roots = folder.ancestors().map(|it| it.join(path));
    let file = roots.find(|it| it.is_file());
    file.ok_or_else(|| format!("there is no {path}"))
}

/// Refuses what a crate's MIR doesn't show any more. Rattle's `usize::BITS` is 64, also with pointers of 32 bits, and MIR has only that
/// number. So `BITS` has to be of a type that has as many on each target, which no macro or alias shows. Nor may there be an `asm fn`,
/// whose machine code is for x86-64.
pub fn check_text(path: &str, text: &str) -> Result<()> {
    let lines = text.lines().enumerate();
    let lines = lines.filter(|(_, line)| !line.trim_start().starts_with("//"));
    let all: Vec<(usize, &str)> = lines
        .flat_map(|(number, line)| words(line).map(move |word| (number + 1, word)))
        .collect();
    for (index, (line, word)) in all.iter().enumerate() {
        let before = |count: usize| index.checked_sub(count).map_or("", |it| all[it].1);
        let refused = |what: &str| {
            Err(format!(
                "no translation on wasm32 for {what}, in {path}:{line}"
            ))
        };
        if *word == "BITS" && before(1) == "::" && !FIXED.contains(&before(2)) {
            let owner = match before(2) {
                ">" => format!("{}{}>", before(4), before(3)),
                it => it.to_string(),
            };
            return refused(&format!(
                "`{owner}::BITS`, which Rattle's `core` has as 64 for an `usize` and an `isize` on each target"
            ));
        }
        if *word == "fn" && before(1) == "asm" {
            return refused("an `asm fn`");
        }
    }
    Ok(())
}

/// The names in a line, its `::`, and each other sign by itself.
fn words(line: &str) -> impl Iterator<Item = &str> {
    let mut rest = line;
    std::iter::from_fn(move || {
        rest = rest.trim_start();
        let first = rest.chars().next()?;
        let is_name = |it: char| it.is_alphanumeric() || it == '_';
        let end = match first {
            it if is_name(it) => rest.find(|it| !is_name(it)).unwrap_or(rest.len()),
            ':' if rest.starts_with("::") => 2,
            it => it.len_utf8(),
        };
        let (word, after) = rest.split_at(end);
        rest = after;
        Some(word)
    })
}
