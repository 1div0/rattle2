//! Carry the same models and reviewed contracts into every program that calls a facade.

use crate::Files;
use rattle_lower::binding::{AXIOMS, Binding};
use rattle_lower::library::Library;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

type Result<T> = std::result::Result<T, String>;

#[derive(Default, Debug, Clone, Deserialize)]
#[serde(default)]
pub(crate) struct Drivers {
    drivers: BTreeSet<String>,
    imports: BTreeMap<String, String>,
    opaque: BTreeSet<String>,
    #[serde(skip)]
    models: BTreeMap<String, String>,
    #[serde(skip)]
    axioms: Vec<String>,
}

#[derive(Deserialize)]
struct Manifest {
    c: Option<Drivers>,
}

impl Drivers {
    pub fn read(source: &Library) -> Result<Self> {
        if source.interface.imports.is_empty() {
            return Ok(Self::default());
        }
        let mut all = Self::default();
        for name in &source.crates {
            let folder = &source.crate_folders[name];
            let read = |file: &str| rattle_ir::proof::read(&folder.join(file));
            let config: Manifest =
                toml::from_str(&read("snek.toml")?).map_err(|it| it.to_string())?;
            let Some(own) = config.c.filter(|it| !it.drivers.is_empty()) else {
                continue;
            };
            let binding = Binding {
                imports: own.imports,
                ..Binding::default()
            };
            let text = read(AXIOMS)?;
            binding
                .check_axioms(&source.interface, &text)
                .map_err(|it| format!("{name}/{AXIOMS}: {it}"))?;
            all.axioms.push(text);
            all.models.insert(name.clone(), read("src/driver.rt")?);
            all.drivers.extend(own.drivers);
            all.opaque.extend(own.opaque);
            for (path, symbol) in binding.imports {
                if all.imports.insert(path.clone(), symbol).is_some() {
                    return Err(format!("two drivers for {path}"));
                }
            }
        }
        let binding = Binding {
            imports: all.imports.clone(),
            ..Binding::default()
        };
        binding.check_facade(&source.interface)?;
        binding.check(Some(&source.interface))?;
        Ok(all)
    }

    pub fn add(&self, name: &str, files: &mut Files) -> Result<()> {
        if self.drivers.is_empty() {
            return Ok(());
        }
        let find = |file: &str| files.iter().position(|it| it.0 == format!("{name}/{file}"));
        let manifest = find("snek.toml").ok_or("missing glue manifest")?;
        let main = find("src/main.rt").ok_or("missing glue root")?;
        let axioms = find(AXIOMS);
        // Keep the generators' formatting, including the width of string arrays.
        let text = &mut files[manifest].1;
        let table: Manifest = toml::from_str(text).map_err(|it| it.to_string())?;
        let glue = table.c.ok_or("missing [c]")?;
        let mut insert = crate::rattle::list("drivers", self.drivers.iter().cloned());
        let opaque = glue.opaque.union(&self.opaque).cloned();
        if !glue.opaque.is_empty() {
            let start = text.find("opaque = [").ok_or("missing c.opaque")?;
            let end = text[start..].find("]\n").ok_or("unfinished c.opaque")?;
            text.replace_range(start..start + end + 2, "");
        }
        if !glue.opaque.is_empty() || !self.opaque.is_empty() {
            insert += &crate::rattle::list("opaque", opaque);
        }
        let at = text.find("[c]\n").ok_or("missing [c]")? + "[c]\n".len();
        text.insert_str(at, &insert);
        if glue.imports.is_empty() {
            *text += "\n[c.imports]\n";
        }
        let mut insert = String::new();
        for (path, symbol) in &self.imports {
            if glue.imports.contains_key(path) {
                return Err(format!("driver replaces a glue import: {path}"));
            }
            let _ = writeln!(insert, "\"{path}\" = \"{symbol}\"");
        }
        let at = text.find("[c.imports]\n").ok_or("missing [c.imports]")? + "[c.imports]\n".len();
        text.insert_str(at, &insert);
        for (of, model) in &self.models {
            let _ = writeln!(files[main].1, "mod driver_{of};");
            files.push((format!("{name}/src/driver_{of}.rt"), model.clone()));
        }
        // The verifier compares in declaration-path order across the whole program.
        let mut contracts = BTreeMap::new();
        let mut header = "";
        let glue = axioms.map(|at| &files[at].1);
        for text in self.axioms.iter().chain(glue) {
            let mut entries = text.split("\naxiom ");
            header = entries.next().ok_or("missing axiom header")?;
            for entry in entries {
                let (path, _) = entry.split_once(',').ok_or("invalid axiom entry")?;
                if contracts.insert(path, entry).is_some() {
                    return Err(format!("duplicate axiom for {path}"));
                }
            }
        }
        let mut text = header.to_owned();
        for entry in contracts.into_values() {
            text += "\naxiom ";
            text += entry;
        }
        match axioms {
            Some(at) => files[at].1 = text,
            None => files.push((format!("{name}/{AXIOMS}"), text)),
        }
        Ok(())
    }
}
