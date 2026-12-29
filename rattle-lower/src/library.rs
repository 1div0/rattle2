//! What a library is made of: a proven crate with its `snek.toml`, or several, which a `library.toml` lists.

use crate::export::{self, ExportSchema};
use crate::mono::{self, LoweredUnit, RuntimeHook};
use rattle_ir::interface::Interface;
use rattle_ir::pkg::Package;
use rattle_ir::proof::{self, HASH, read};
use rattle_ir::syntax::Program;
use rattle_ir::types::Types;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, String>;

/// The manifest of a library of several crates, in a folder of its own.
pub const MANIFEST: &str = "library.toml";

/// What the crate that a library is has of its own, beside its modules.
const TAKEN: [&str; 4] = ["api", "mir", "rt", "simd"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    /// What the library is called, in Rust too.
    name: String,
    crates: Vec<Listed>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Listed {
    /// The proven crate. One without a proof of its own has to be a part of another's.
    #[serde(rename = "crate")]
    of: String,
    /// What its module is called, if not as the crate.
    module: Option<String>,
    /// The `[rs] exports` that it has here, where `a::b::*` is all of those below `a::b` but the `interpreted` ones, which are for
    /// tests. Without this it has all but those.
    exports: Option<Vec<String>>,
}

/// One crate of Rust, made of one proven crate or of several.
#[derive(Debug)]
pub struct Library {
    pub name: String,
    /// All items of its crates. One that two have is there once.
    pub program: Program,
    pub interface: Interface,
    /// The crates, as MIR names them, whose proofs these are.
    pub crates: Vec<String>,
    /// The resolved folders of the crates listed by a `library.toml`, and of unlisted dependencies
    /// whose names resolve uniquely.
    pub crate_folders: BTreeMap<String, PathBuf>,
    pub modules: Vec<Module>,
    /// The Rust module that takes the place of a Rattle crate.
    pub stand_ins: BTreeMap<String, String>,
    /// Source-path aliases declared by the crates in this library.
    pub aliases: BTreeMap<String, String>,
}

impl Library {
    /// The library of this folder, which has a `library.toml` or is a proven crate's. [`proof::package`] has its package.
    pub fn read(folder: &Path) -> Result<Library> {
        let read = || match folder.join(MANIFEST).exists() {
            true => Library::of_several(folder, &proof::package),
            false => Library::of_crate(folder, proof::package(folder)?, None),
        };
        read().map_err(|error| format!("{}: {error}", folder.display()))
    }

    /// The crate in this folder alone, if this is its package. Safe Rust can call these exports, or those of its `snek.toml`.
    pub fn of_crate(
        folder: &Path,
        package: Package,
        exports: Option<&[String]>,
    ) -> Result<Library> {
        let own = config::of(folder)?.ok_or("its snek.toml has no [rs]")?;
        let exports = exports.unwrap_or(&own.exports);
        let first = exports.first().ok_or("the config has no exports")?;
        let (name, _) = first
            .split_once("::")
            .ok_or("an export has to be a path that starts at its crate")?;
        let Package { program, interface } = package;
        if name != interface.name {
            return Err(format!(
                "its first export has to be of the crate {}",
                interface.name
            ));
        }
        if let Some(path) = interface.imports.keys().next() {
            return Err(format!(
                "no translation for {path}, which its crate only declares in an `unsafe extern \"Rattle\"`: `snek c` puts a function of C's in its place"
            ));
        }
        Ok(Library {
            name: name.to_string(),
            program,
            interface,
            crates: vec![name.to_string()],
            crate_folders: [(name.to_string(), folder.to_path_buf())]
                .into_iter()
                .collect(),
            modules: vec![Module {
                name: None,
                of: name.to_string(),
                exports: exports.to_vec(),
                avx2: own.avx2,
                avx2_roots: own.avx2_roots,
            }],
            stand_ins: own.stand_ins,
            aliases: own.aliases,
        })
    }

    /// The library whose `library.toml` is in this folder, where `package` gives that of a crate's folder.
    pub fn of_several(
        folder: &Path,
        package: &dyn Fn(&Path) -> Result<Package>,
    ) -> Result<Library> {
        let manifest: Manifest = toml::from_str(&read(&folder.join(MANIFEST))?)
            .map_err(|error| format!("{MANIFEST}: {error}"))?;
        let here = folder.canonicalize().map_err(|error| error.to_string())?;
        let rattle = config::rattle(&here)?;
        let mut library: Option<Library> = None;
        let mut configs = Vec::new();
        let mut crate_folders = BTreeMap::new();
        for it in &manifest.crates {
            let folder = config::named(&rattle, &it.of)?;
            crate_folders.insert(it.of.clone(), folder.clone());
            let own = config::of(&folder)?;
            if folder.join(HASH).exists() {
                let failed = |error| format!("{}: {error}", it.of);
                let one = Library::of_crate(&folder, package(&folder)?, None).map_err(failed)?;
                library = Some(match library {
                    None => one,
                    Some(all) => all.join(one).map_err(failed)?,
                });
            }
            configs.push(own);
        }
        let mut library = library.ok_or("none of its crates has a proof")?;
        for config in configs.iter().flatten() {
            config::merge_aliases(&mut library.aliases, config.aliases.clone())?;
        }
        let paths = library
            .interface
            .functions
            .keys()
            .chain(library.interface.types.keys());
        for path in paths {
            let name = crate_of(path).to_string();
            if !crate_folders.contains_key(&name)
                && let Ok(folder) = config::named(&rattle, &name)
            {
                crate_folders.insert(name, folder);
            }
        }
        library.crate_folders = crate_folders;
        library.modules = modules(&manifest.name, &manifest.crates, &configs)?;
        for it in &library.modules {
            let start = format!("{}::", it.of);
            let interface = &library.interface;
            let mut paths = interface.functions.keys().chain(interface.types.keys());
            if !paths.any(|it| it.starts_with(&start)) {
                let of = &it.of;
                return Err(format!("none of its proofs has a public item of {of}"));
            }
        }
        library.name = manifest.name;
        is_name(&library.name)?;
        Ok(library)
    }

    /// Both in one program.
    fn join(mut self, more: Library) -> Result<Library> {
        for it in [&self, &more] {
            if let Some(name) = it.stand_ins.keys().next() {
                return Err(format!(
                    "no library of several crates for one with a stand-in, as of {name}"
                ));
            }
            if !Types::new(&it.program).has_own_heap() {
                return Err(
                    "no library of several crates for one with a `#[global_allocator]`".into(),
                );
            }
        }
        self.program.join(more.program)?;
        self.interface.join(more.interface)?;
        self.crates.extend(more.crates);
        self.crate_folders.extend(more.crate_folders);
        config::merge_aliases(&mut self.aliases, more.aliases)?;
        Ok(self)
    }

    /// Select the safe boundary once, including its conversions and destructors, before freezing the program.
    pub fn lower(&self, hooks: &[RuntimeHook]) -> Result<LoweredUnit<'_>> {
        let mut types = Types::new(&self.program);
        let modules = self
            .modules
            .iter()
            .map(|it| export::Module {
                name: it.name.as_deref(),
                of: &it.of,
                interface: &self.interface,
            })
            .collect();
        let mut exports = ExportSchema::new(modules, None, self.stand_ins.keys());
        exports.aliases = self.aliases.clone();
        exports.has_own_heap = types.has_own_heap();
        let entries = crate::safe::prepare(self, &mut types, &mut exports)?;
        let request = mono::Request {
            entries: &entries,
            hooks,
            ..mono::Request::default()
        };
        Ok(mono::lower(types, exports, &request))
    }
}

/// What each module exports. A function is in the module of its own crate, whichever crate's exports it is one of.
fn modules(library: &str, listed: &[Listed], configs: &[Option<Config>]) -> Result<Vec<Module>> {
    let mut modules: Vec<Module> = Vec::new();
    for (it, config) in listed.iter().zip(configs) {
        let name = it.module.as_ref().unwrap_or(&it.of).clone();
        is_name(&name)?;
        if TAKEN.contains(&name.as_str()) || name == library {
            return Err(format!(
                "no module can be called `{name}`, as the library has that name for something else"
            ));
        }
        for other in &modules {
            if other.name.as_ref() == Some(&name) {
                return Err(format!("two modules are called `{name}`"));
            }
            if other.of == it.of {
                return Err(format!("it lists {} twice", it.of));
            }
        }
        modules.push(Module {
            name: Some(name),
            of: it.of.clone(),
            exports: Vec::new(),
            avx2: config.as_ref().map_or(Avx2::Off, |it| it.avx2),
            avx2_roots: config
                .as_ref()
                .map_or_else(Vec::new, |it| it.avx2_roots.clone()),
        });
    }
    // Each crate's own tests cover its exports, and nothing else.
    let mut tested: BTreeMap<&String, bool> = BTreeMap::new();
    for config in configs.iter().flatten() {
        let all = config.exports.iter();
        tested.extend(all.map(|it| (it, config.interpreted.contains(it))));
    }
    // The functions of crates that aren't listed, with the module that has each.
    let mut others: BTreeMap<String, usize> = BTreeMap::new();
    for (at, (it, config)) in listed.iter().zip(configs).enumerate() {
        for path in chosen(it, config.as_ref(), &tested)? {
            match modules.iter().position(|it| it.of == crate_of(&path)) {
                Some(home) => {
                    let exports = &mut modules[home].exports;
                    if !exports.contains(&path) {
                        exports.push(path);
                    }
                }
                None => {
                    if let Some(other) = others.insert(path.clone(), at).filter(|it| *it != at) {
                        let names = [other, at].map(|it| modules[it].name.as_deref());
                        return Err(twice(&path, names.map(Option::unwrap_or_default)));
                    }
                    modules[at].exports.push(path);
                }
            }
        }
    }
    Ok(modules)
}

/// The exports that the manifest gives a crate.
fn chosen(
    it: &Listed,
    config: Option<&Config>,
    tested: &BTreeMap<&String, bool>,
) -> Result<Vec<String>> {
    let Some(exports) = &it.exports else {
        let all = config.into_iter().flat_map(|config| {
            let is_test = |path: &&String| !config.interpreted.contains(path);
            config.exports.iter().filter(is_test)
        });
        return Ok(all.cloned().collect());
    };
    let mut found = Vec::new();
    for path in exports {
        let start = path.strip_suffix('*').filter(|it| it.ends_with("::"));
        let before = found.len();
        match start {
            Some(start) => {
                let all = tested.iter().filter(|it| it.0.starts_with(start) && !it.1);
                found.extend(all.map(|it| (*it.0).clone()));
            }
            None => found.extend(tested.contains_key(path).then(|| path.clone())),
        }
        if found.len() == before {
            return Err(format!(
                "{path} isn't in the `[rs] exports` of a crate that it lists, whose tests would cover it"
            ));
        }
    }
    Ok(found)
}

/// Checks a name that every language can have.
fn is_name(name: &str) -> Result<()> {
    let is_plain = name.starts_with(|it: char| it.is_ascii_lowercase())
        && name
            .chars()
            .all(|it| it.is_ascii_lowercase() || it.is_ascii_digit() || it == '_');
    match is_plain {
        true => Ok(()),
        false => Err(format!(
            "`{name}` isn't a name of lowercase letters, digits and `_`"
        )),
    }
}
/// A crate of the library, and what safe Rust can call of it.
#[derive(Clone, Debug)]
pub struct Module {
    /// None for the library's root, where a crate is alone.
    pub name: Option<String>,
    /// The crate, as MIR names it.
    pub of: String,
    pub exports: Vec<String>,
    pub avx2: Avx2,
    pub avx2_roots: Vec<String>,
}

/// Where Rust checks the CPU for AVX2 and FMA, independently for each module of a library.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(try_from = "toml::Value")]
pub enum Avx2 {
    #[default]
    Off,
    Exports,
    Leaves,
}

impl TryFrom<toml::Value> for Avx2 {
    type Error = &'static str;

    fn try_from(value: toml::Value) -> std::result::Result<Self, Self::Error> {
        match value {
            toml::Value::Boolean(false) => Ok(Self::Off),
            toml::Value::Boolean(true) => Ok(Self::Exports),
            toml::Value::String(it) if it == "leaves" => Ok(Self::Leaves),
            _ => Err(r#"`avx2` must be false, true or "leaves""#),
        }
    }
}

impl Avx2 {
    pub fn check(self, roots: &[String]) -> Result<()> {
        if self != Self::Leaves && !roots.is_empty() {
            return Err(r#"`avx2_roots` requires `avx2 = "leaves"`"#.into());
        }
        Ok(())
    }
}

/// Why two modules can't both have an item of a crate that the library doesn't list.
pub fn twice(path: &str, modules: [&str; 2]) -> String {
    let ([one, two], of) = (modules, crate_of(path));
    format!(
        "the modules `{one}` and `{two}` would each define {path}. List its crate `{of}` too, whose module then has it"
    )
}

/// The crate of an item, as its path starts.
pub fn crate_of(path: &str) -> &str {
    path.split("::").next().unwrap_or_default()
}
/// The end of a path as a Rust name.
pub fn short(path: &str) -> String {
    let end = path.rsplit("::").next().unwrap_or(path);
    end.chars()
        .map(|it| if it.is_ascii_alphanumeric() { it } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::config;
    use std::collections::BTreeMap;

    #[test]
    fn no_alias_keeps_raw_mir_path() {
        let aliases = BTreeMap::new();
        assert_eq!(config::alias(&aliases, "raw::Type"), Ok("raw::Type".into()));
    }

    #[test]
    fn an_alias_rewrites_paths_inside_type_names() {
        let aliases = BTreeMap::from([("raw::module".into(), "public::module".into())]);
        assert_eq!(
            config::alias(&aliases, "Option<raw::module::Type>"),
            Ok("Option<public::module::Type>".into())
        );
    }

    #[test]
    fn overlapping_aliases_are_refused() {
        let aliases = BTreeMap::from([
            ("raw".into(), "public".into()),
            ("raw::module".into(), "other".into()),
        ]);
        let error = config::alias(&aliases, "raw::module::Type").unwrap_err();
        assert!(error.contains("overlapping"), "{error}");
    }
}

use config::Config;
pub mod config {
    use super::{Avx2, BTreeMap, Deserialize, Path, PathBuf, Result, read};
    /// A crate's `snek.toml`. `snek` has the rest of it, and refuses a key that it doesn't know.
    #[derive(Debug, Deserialize)]
    struct Manifest {
        rs: Option<Config>,
        #[serde(default)]
        aliases: BTreeMap<String, String>,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "kebab-case")]
    pub struct Config {
        /// The name of its package, if that isn't its folder's.
        pub package: Option<String>,
        /// The functions that safe Rust can call. The first is of the crate itself, and the others may be of crates that it uses.
        pub exports: Vec<String>,
        /// Those that a file in `mir/` has the interpreter's answers of.
        #[serde(default)]
        pub interpreted: Vec<String>,
        /// The Rust module that takes the place of a Rattle crate.
        #[serde(default)]
        pub stand_ins: BTreeMap<String, String>,
        /// Source-path aliases used by generated foreign-language names.
        #[serde(default)]
        pub aliases: BTreeMap<String, String>,
        #[serde(default)]
        pub avx2: Avx2,
        #[serde(default, rename = "avx2_roots")]
        pub avx2_roots: Vec<String>,
    }

    /// Checks and combines source-path aliases from crate manifests.
    pub fn merge_aliases(
        all: &mut BTreeMap<String, String>,
        more: BTreeMap<String, String>,
    ) -> Result<()> {
        for (from, to) in more {
            if let Some(previous) = all.insert(from.clone(), to.clone())
                && previous != to
            {
                return Err(format!(
                    "conflicting aliases for `{from}`: `{previous}` and `{to}`"
                ));
            }
        }
        validate_aliases(all)
    }

    /// Applies one manifest alias to a MIR path.
    pub fn alias(aliases: &BTreeMap<String, String>, path: &str) -> Result<String> {
        validate_aliases(aliases)?;
        let mut result = path.to_string();
        for (from, to) in aliases {
            let mut at = 0;
            while let Some(found) = result[at..].find(from) {
                let start = at + found;
                let end = start + from.len();
                let before = start == 0
                    || !result.as_bytes()[start - 1].is_ascii_alphanumeric()
                        && result.as_bytes()[start - 1] != b'_';
                let after = end == result.len() || result[end..].starts_with("::");
                if before && after {
                    result.replace_range(start..end, to);
                    at = start + to.len();
                } else {
                    at = end;
                }
            }
        }
        Ok(result)
    }

    fn validate_aliases(aliases: &BTreeMap<String, String>) -> Result<()> {
        for (from, to) in aliases {
            let valid = |path: &str| {
                !path.is_empty()
                    && !path.starts_with("::")
                    && !path.ends_with("::")
                    && !path.split("::").any(|part| part.is_empty())
            };
            if !valid(from) || !valid(to) || from == to {
                return Err(format!("invalid alias `{from}` = `{to}`"));
            }
        }
        let all: Vec<_> = aliases.keys().collect();
        for (at, one) in all.iter().enumerate() {
            if all.iter().skip(at + 1).any(|two| {
                two.starts_with(&format!("{one}::")) || one.starts_with(&format!("{two}::"))
            }) {
                return Err(format!("overlapping aliases include `{one}`"));
            }
        }
        Ok(())
    }

    /// The `snek.toml` at a repository's root, of which `snek` has the rest.
    #[derive(Debug, Deserialize)]
    struct Root {
        crates_dir: Option<PathBuf>,
    }

    /// The root of the repository that has this folder, which isn't a proven crate's.
    pub fn root(here: &Path) -> Result<&Path> {
        let root = here.ancestors().find(|it| it.join("snek.toml").exists());
        Ok(root.ok_or("no folder above it has a snek.toml")?)
    }

    /// The folder of the proven crates in the repository that has this one.
    pub fn rattle(here: &Path) -> Result<PathBuf> {
        let root = root(here)?;
        let config = root.join("snek.toml");
        let own: Root = toml::from_str(&read(&config)?)
            .map_err(|error| format!("{}: {error}", config.display()))?;
        Ok(root.join(own.crates_dir.unwrap_or_else(|| "rattle".into())))
    }

    /// The `[rs]` of the crate in this folder.
    pub fn of(folder: &Path) -> Result<Option<Config>> {
        let mut manifest = parse_config(&folder.join("snek.toml"))?;
        let mut rs = manifest.rs.take();
        let aliases = manifest.aliases;
        if let Some(config) = &mut rs {
            merge_aliases(&mut config.aliases, aliases)?;
        } else if !aliases.is_empty() {
            return Err("snek.toml has `aliases` but no [rs]".into());
        }
        if let Some(it) = &rs {
            it.avx2.check(&it.avx2_roots)?;
        }
        Ok(rs)
    }

    /// The folders of all crates that have a `snek.toml`.
    fn crates(rattle: &Path) -> Result<Vec<PathBuf>> {
        let mut found = Vec::new();
        // The deepest are in a folder of another crate.
        let mut folders = subfolders(rattle)?;
        while let Some(folder) = folders.pop() {
            let config = folder.join("snek.toml");
            if !config.exists() {
                continue;
            }
            folders.extend(subfolders(&folder)?);
            found.push(folder);
        }
        Ok(found)
    }

    /// The folder of the crate of this name, which has to be one of ours.
    pub fn named(rattle: &Path, name: &str) -> Result<PathBuf> {
        let mut found = crates(rattle)?;
        found.retain(|it| it.file_name().is_some_and(|it| it == name));
        match <[PathBuf; 1]>::try_from(found) {
            Ok([it]) => Ok(it),
            Err(found) => Err(format!("{} crates are called `{name}`", found.len())),
        }
    }

    fn subfolders(folder: &Path) -> Result<Vec<PathBuf>> {
        let failed = |error| format!("can't read {}: {error}", folder.display());
        let mut found = Vec::new();
        for entry in std::fs::read_dir(folder).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            if entry.file_type().map_err(failed)?.is_dir() {
                found.push(entry.path());
            }
        }
        Ok(found)
    }

    fn parse_config(config: &Path) -> Result<Manifest> {
        toml::from_str(&read(config)?).map_err(|error| format!("{}: {error}", config.display()))
    }
}
