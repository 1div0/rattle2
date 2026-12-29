//! MIR to check the translation of: a crate's, or that of a file.

use crate::llvm;
use crate::module::{Module, Report};
use mir2llvm::web::{Description, Source as WebSource};
use mir2llvm::{Binding, Facts, Options, Request, Target};
use rattle_ir::interface::Interface;
use rattle_ir::pkg::Package;
use rattle_ir::syntax::Program;
use rattle_ir::types::Types;
use rattle_lower::lines::Lines;
use std::path::Path;

mod description;

pub struct Subject {
    program: Program,
    interface: Option<Interface>,
    stand_ins: Vec<String>,
    exports: Vec<String>,
    target: Target,
    /// Where each statement is written, for messages. Most crates have none.
    lines: Option<Lines>,
    binding: Option<Binding>,
    web: Option<WebSource>,
    plain: Vec<String>,
}

impl Subject {
    /// Reads a crate's folder, without those of its exports that have no translation for this target.
    pub fn of_crate(
        folder: &Path,
        package: Package,
        target: Target,
        untranslated: &[String],
    ) -> Result<Subject, String> {
        Self::of_crate_kind(folder, package, target, untranslated, None)
    }

    /// Check both sets of wasm32 shells against a single graph of internal bodies.
    /// Plain exclusions never remove a requested web export.
    pub fn of_web_crate(
        folder: &Path,
        package: Package,
        untranslated: &[String],
        selected: &[String],
    ) -> Result<Subject, String> {
        Self::of_crate_kind(
            folder,
            package,
            Target::Wasm32,
            untranslated,
            Some(selected),
        )
    }

    fn of_crate_kind(
        folder: &Path,
        package: Package,
        target: Target,
        untranslated: &[String],
        selected: Option<&[String]>,
    ) -> Result<Subject, String> {
        let path = folder.join("snek.toml");
        let text = std::fs::read_to_string(&path).map_err(|it| format!("{path:?}: {it}"))?;
        let manifest: toml::Table = text.parse().map_err(|it| format!("{path:?}: {it}"))?;
        let c = manifest.get("c").and_then(|it| it.as_table());
        let rs = manifest.get("rs").and_then(|it| it.as_table());
        let js = manifest.get("js").and_then(|it| it.as_table());
        let binding = c.map(parse_binding).transpose()?;
        let mut exports: Vec<String> = match (&binding, rs, js) {
            (Some(binding), _, _) => binding.exports.keys().cloned().collect(),
            (None, Some(rs), _) => list(rs, "exports")?,
            (None, None, Some(js)) => map(js, "exports")?.into_keys().collect(),
            _ => return Err("the crate has no [rs], [c] or [js]".into()),
        };
        let web_paths = selected.map(|paths| {
            if paths.is_empty() {
                exports.clone()
            } else {
                paths.to_vec()
            }
        });
        let stand_ins = rs
            .and_then(|it| it.get("stand-ins"))
            .and_then(|it| it.as_table());
        if exports.is_empty() {
            return Err("the crate exports nothing".into());
        }
        if selected.is_some() && binding.is_some() {
            return Err("a web subject cannot have a C binding".into());
        }
        let Package { program, interface } = package;
        for it in untranslated {
            if let Some(index) = exports.iter().position(|own| own == it) {
                exports.remove(index);
            } else {
                return Err(format!("{it} isn't an export"));
            }
        }
        let (web, plain) = if let Some(paths) = web_paths {
            let plain = std::mem::replace(&mut exports, paths);
            (Some(WebSource::read(folder, exports.clone())?), plain)
        } else {
            (None, Vec::new())
        };
        let own = Subject {
            program,
            interface: Some(interface),
            stand_ins: stand_ins
                .into_iter()
                .flatten()
                .map(|it| it.0.clone())
                .collect(),
            exports,
            target,
            // Nothing that is checked depends on them.
            lines: Lines::read(folder).ok(),
            binding,
            plain,
            web,
        };
        for it in untranslated {
            if own.translate(std::slice::from_ref(it)).is_ok() {
                return Err(format!(
                    "{it} has a translation now, so take it off the list"
                ));
            }
        }
        Ok(own)
    }

    /// Takes the MIR of a file.
    pub fn of_file(path: &Path, target: Target, exports: Vec<String>) -> Result<Subject, String> {
        let mir = std::fs::read_to_string(path).map_err(|it| format!("{path:?}: {it}"))?;
        Ok(Subject {
            program: rattle_ir::parse::parse(&mir)?,
            interface: None,
            stand_ins: Vec::new(),
            exports,
            target,
            lines: None,
            binding: None,
            web: None,
            plain: Vec::new(),
        })
    }

    /// The module as `snek` ships it, with every fact on. For wasm32 it has none, as Rattle proves each for 64 bits alone.
    fn translate(&self, exports: &[String]) -> Result<String, String> {
        let request = Request {
            exports: if self.binding.is_some() { &[] } else { exports },
            binding: self.binding.as_ref(),
            interface: self.interface.as_ref(),
            stand_ins: &self.stand_ins,
            ..Request::default()
        };
        let options = Options {
            target: self.target,
            facts: match self.target {
                Target::Wasm32 => Facts::default(),
                _ => Facts::ALL,
            },
            ..Options::default()
        };
        mir2llvm::translate(&self.program, &request, &options).map(|it| it.text)
    }

    /// Translates it, and goes through all of both.
    pub fn walk(&self) -> Result<Vec<Report>, String> {
        if let Some(source) = &self.web {
            let options = Options {
                target: self.target,
                facts: Facts::default(),
                ..Options::default()
            };
            let web = mir2llvm::web::emit(source, &options, &self.plain)?;
            return walk_web(self, &web.module.text, &web.description);
        }
        let module = self.translate(&self.exports).map_err(|why| {
            let is_wrong = |it: &&String| self.translate(std::slice::from_ref(it)).is_err();
            let wrong: Vec<&String> = self.exports.iter().filter(is_wrong).collect();
            format!("{why}\nthese exports have no translation: {wrong:?}")
        })?;
        if self.binding.is_some() {
            return walk_c(
                &self.program,
                &module,
                self.interface.as_ref().ok_or("missing C interface")?,
                self.binding.as_ref().ok_or("C subject has no Binding")?,
            );
        }
        let mut reports = walk(&self.program, &module, &self.exports)?;
        if let Some(lines) = &self.lines {
            reports.iter_mut().for_each(|it| it.add_lines(lines));
        }
        Ok(reports)
    }
}

fn list(table: &toml::Table, key: &str) -> Result<Vec<String>, String> {
    table
        .get(key)
        .and_then(toml::Value::as_array)
        .ok_or_else(|| format!("{key} isn't a list of paths"))?
        .iter()
        .map(|it| {
            it.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("{key} has a non-string path"))
        })
        .collect()
}

fn set(table: &toml::Table, key: &str) -> Result<std::collections::BTreeSet<String>, String> {
    Ok(list(table, key)?.into_iter().collect())
}

fn map(
    table: &toml::Table,
    key: &str,
) -> Result<std::collections::BTreeMap<String, String>, String> {
    table
        .get(key)
        .and_then(toml::Value::as_table)
        .ok_or_else(|| format!("{key} isn't a map of paths"))?
        .iter()
        .map(|(path, name)| {
            Ok((
                path.clone(),
                name.as_str()
                    .ok_or_else(|| format!("{key}.{path} isn't a string"))?
                    .to_owned(),
            ))
        })
        .collect()
}

fn optional_set(
    table: &toml::Table,
    key: &str,
) -> Result<std::collections::BTreeSet<String>, String> {
    match table.get(key) {
        None => Ok(Default::default()),
        Some(_) => set(table, key),
    }
}

fn optional_map(
    table: &toml::Table,
    key: &str,
) -> Result<std::collections::BTreeMap<String, String>, String> {
    match table.get(key) {
        None => Ok(Default::default()),
        Some(_) => map(table, key),
    }
}

fn parse_binding(table: &toml::Table) -> Result<Binding, String> {
    Ok(Binding {
        jni: table
            .get("jni")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false),
        exports: map(table, "exports")?,
        imports: optional_map(table, "imports")?,
        opaque: optional_set(table, "opaque")?,
        handles: optional_set(table, "handles")?,
        pointers: optional_set(table, "pointers")?,
        borrows: optional_set(table, "borrows")?,
        values: optional_map(table, "values")?,
    })
}

/// Goes through all of a module and the MIR that it should be. What it reports is only true once [`settle`](crate::verdict::settle)
/// has every goal proved.
pub fn walk(program: &Program, module: &str, exports: &[String]) -> Result<Vec<Report>, String> {
    let module = llvm::parse(module)?;
    Ok(Module::new(Types::new(program), &module).check(exports))
}

fn walk_c(
    program: &Program,
    module: &str,
    interface: &Interface,
    binding: &Binding,
) -> Result<Vec<Report>, String> {
    let module = llvm::parse_imports(module, binding.imports.values())?;
    Ok(Module::new(Types::new(program), &module).check_c(binding, interface))
}

fn walk_web(
    subject: &Subject,
    module: &str,
    description: &Description,
) -> Result<Vec<Report>, String> {
    let drops = description::validate(subject, description)?;
    let parsed = llvm::parse(module)?;
    if parsed.target != llvm::Target::Wasm32 {
        return Err("web wrapper target is not wasm32".into());
    }
    Ok(
        Module::new(Types::new(&subject.program), &parsed).check_web(
            description,
            &drops,
            &subject.plain,
        ),
    )
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
mod controls;
