//! Fast semver-style comparison of the public surface recorded by `mirtext`.
//!
//! Rattle proves the MIR that produced these snapshots. This crate is a tested
//! input-side check of the snapshot interface and makes no proof claim.

use rattle_ir::interface::{Impl, Shape, Signature, Type};
use rattle_ir::pkg::Package;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

/// The severity of a comparison.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    #[default]
    None,
    Additive,
    Breaking,
}
impl Level {
    fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Additive => "additive",
            Self::Breaking => "breaking",
        }
    }
}

/// One stable, human-readable change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub path: String,
    pub reason: String,
}
impl Finding {
    fn new(path: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            reason: reason.into(),
        }
    }
}
impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.reason)
    }
}

/// All changes and the limitations of the recorded surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub level: Level,
    pub breaks: Vec<Finding>,
    pub additions: Vec<Finding>,
    pub notes: Vec<String>,
    pub unchecked: Vec<&'static str>,
}
impl Default for Report {
    fn default() -> Self {
        Self {
            level: Level::None,
            breaks: Vec::new(),
            additions: Vec::new(),
            notes: Vec::new(),
            unchecked: UNCHECKED.to_vec(),
        }
    }
}
impl Report {
    fn finish(mut self) -> Self {
        self.level = if !self.breaks.is_empty() {
            Level::Breaking
        } else if !self.additions.is_empty() {
            Level::Additive
        } else {
            Level::None
        };
        self
    }
    /// A dependency-free JSON representation for release tooling.
    pub fn json(&self) -> String {
        fn q(s: &str) -> String {
            format!(
                "\"{}\"",
                s.replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('\n', "\\n")
            )
        }
        let finding =
            |f: &Finding| format!("{{\"path\":{},\"reason\":{}}}", q(&f.path), q(&f.reason));
        let fs = |all: &[Finding]| all.iter().map(finding).collect::<Vec<_>>().join(",");
        let ss = |all: &[String]| all.iter().map(|s| q(s)).collect::<Vec<_>>().join(",");
        let us = self
            .unchecked
            .iter()
            .map(|s| q(s))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"level\":\"{}\",\"breaks\":[{}],\"additions\":[{}],\"notes\":[{}],\"unchecked\":[{}]}}",
            self.level.as_str(),
            fs(&self.breaks),
            fs(&self.additions),
            ss(&self.notes),
            us
        )
    }
}

/// Export roots. `refused` is the `[ffi].refused` set and is treated as a removal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportFilter {
    pub exports: Vec<String>,
    pub refused: Vec<String>,
}
impl ExportFilter {
    pub fn new(exports: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            exports: exports.into_iter().map(Into::into).collect(),
            refused: Vec::new(),
        }
    }
    pub fn with_refused(mut self, refused: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.refused = refused.into_iter().map(Into::into).collect();
        self
    }
}

const UNCHECKED: [&str; 6] = [
    "public constants",
    "traits",
    "type aliases",
    "re-exports",
    "non-From/TryFrom trait impls",
    "AnTT contract expression bodies",
];

/// Compare two snapshots without an export filter.
pub fn diff(old: &Package, new: &Package) -> Report {
    compare(old, new, None)
}
/// Compare two snapshots, optionally restricting gates to reachable export roots.
pub fn compare(old: &Package, new: &Package, filter: Option<&ExportFilter>) -> Report {
    let mut c = Comparator {
        old,
        new,
        filter,
        report: Report::default(),
    };
    c.run();
    c.report.finish()
}
/// Alias useful to callers that have a list from `[rs].exports` directly.
pub fn diff_with_exports(old: &Package, new: &Package, exports: Option<&[String]>) -> Report {
    let filter = exports.map(|it| ExportFilter::new(it.iter().cloned()));
    compare(old, new, filter.as_ref())
}

struct Comparator<'a> {
    old: &'a Package,
    new: &'a Package,
    filter: Option<&'a ExportFilter>,
    report: Report,
}
impl<'a> Comparator<'a> {
    fn run(&mut self) {
        self.functions();
        self.types();
        self.impls();
        self.imports();
        self.targets();
        self.exports();
    }
    fn selected(&self, path: &str, old: bool) -> bool {
        let Some(filter) = self.filter else {
            return true;
        };
        if filter
            .exports
            .iter()
            .any(|root| root == path || path.starts_with(&(root.to_owned() + "::")))
        {
            return true;
        }
        let pkg = if old { self.old } else { self.new };
        let mut seen = BTreeSet::new();
        let mut queue: VecDeque<String> = filter.exports.iter().cloned().collect();
        while let Some(root) = queue.pop_front() {
            if !seen.insert(root.clone()) {
                continue;
            }
            if root == path {
                return true;
            }
            if let Some(sig) = pkg.interface.functions.get(&root) {
                for ty in signature_types(sig) {
                    if ty == path || ty.starts_with(&(path.to_owned() + "::")) {
                        return true;
                    }
                    if pkg.interface.types.contains_key(&ty) {
                        queue.push_back(ty);
                    }
                }
            }
            if let Some(shape) = pkg.interface.types.get(&root) {
                for field in &shape.fields {
                    for ty in type_paths(&field.ty) {
                        if ty == path {
                            return true;
                        }
                        if pkg.interface.types.contains_key(&ty) {
                            queue.push_back(ty);
                        }
                    }
                }
                for variant in shape.variants.iter().flatten() {
                    for field in &variant.fields {
                        for ty in type_paths(&field.ty) {
                            if ty == path {
                                return true;
                            }
                            if pkg.interface.types.contains_key(&ty) {
                                queue.push_back(ty);
                            }
                        }
                    }
                }
            }
        }
        false
    }
    fn gate(&mut self, path: &str, old: bool, f: Finding, breaking: bool) {
        if self.filter.is_none() || self.selected(path, old) {
            if breaking {
                self.report.breaks.push(f)
            } else {
                self.report.additions.push(f)
            }
        } else if !self
            .report
            .notes
            .iter()
            .any(|n| n == &format!("{path}: change is outside the selected exports"))
        {
            self.report
                .notes
                .push(format!("{path}: change is outside the selected exports"));
        }
    }
    fn functions(&mut self) {
        for path in self.old.interface.functions.keys() {
            if !self.new.interface.functions.contains_key(path) {
                self.gate(
                    path,
                    true,
                    Finding::new(format!("function {path}"), "removed"),
                    true,
                );
            }
        }
        for (path, new) in &self.new.interface.functions {
            if !self.old.interface.functions.contains_key(path) {
                self.gate(
                    path,
                    false,
                    Finding::new(format!("function {path}"), "added"),
                    false,
                );
            } else if let Some(old) = self.old.interface.functions.get(path) {
                self.compare_signature(path, old, new);
            }
        }
    }
    fn compare_signature(&mut self, path: &str, old: &Signature, new: &Signature) {
        let p = format!("function {path}");
        if old.owner != new.owner {
            self.gate(path, true, Finding::new(&p, "owner changed"), true);
        }
        if old.receiver != new.receiver {
            self.gate(path, true, Finding::new(&p, "receiver changed"), true);
        }
        let old_types: Vec<_> = old.parameters.iter().map(|x| &x.ty).collect();
        let new_types: Vec<_> = new.parameters.iter().map(|x| &x.ty).collect();
        if old_types != new_types {
            self.gate(
                path,
                true,
                Finding::new(&p, "parameter types or count changed"),
                true,
            );
        }
        if old.result != new.result {
            self.gate(path, true, Finding::new(&p, "return type changed"), true);
        }
        if old.generics != new.generics {
            self.gate(path, true, Finding::new(&p, "generics changed"), true);
        }
        if old.lifetimes != new.lifetimes {
            self.gate(path, true, Finding::new(&p, "lifetimes changed"), true);
        }
        if old.is_unsafe != new.is_unsafe {
            self.gate(
                path,
                true,
                Finding::new(
                    &p,
                    if new.is_unsafe {
                        "became unsafe"
                    } else {
                        "dropped unsafe"
                    },
                ),
                new.is_unsafe,
            );
        }
        if old.is_total != new.is_total {
            self.gate(
                path,
                true,
                Finding::new(
                    &p,
                    if new.is_total {
                        "became total"
                    } else {
                        "lost totality"
                    },
                ),
                !new.is_total,
            );
        }
        let mut clause_changes = Vec::new();
        clauses(&p, &old.clauses, &new.clauses, |f, b| {
            clause_changes.push((f, b))
        });
        for (f, b) in clause_changes {
            self.gate(path, true, f, b);
        }
    }
    fn types(&mut self) {
        for path in self.old.interface.types.keys() {
            if !self.new.interface.types.contains_key(path) {
                self.gate(
                    path,
                    true,
                    Finding::new(format!("type {path}"), "removed"),
                    true,
                );
            }
        }
        for (path, new) in &self.new.interface.types {
            match self.old.interface.types.get(path) {
                None => self.gate(
                    path,
                    false,
                    Finding::new(format!("type {path}"), "added"),
                    false,
                ),
                Some(old) => self.shape(path, old, new),
            }
        }
    }
    fn shape(&mut self, path: &str, old: &Shape, new: &Shape) {
        let p = format!("type {path}");
        if old.variants.is_some() != new.variants.is_some() {
            self.gate(
                path,
                true,
                Finding::new(&p, "struct/enum kind changed"),
                true,
            );
        }
        for (name, why) in [
            ("generics", old.generics != new.generics),
            ("lifetimes", old.lifetimes != new.lifetimes),
            ("reprs", old.reprs != new.reprs),
        ] {
            if why {
                self.gate(
                    path,
                    true,
                    Finding::new(&p, format!("{name} changed")),
                    true,
                );
            }
        }
        for tr in ["Clone", "Debug", "PartialEq", "Eq", "Hash"] {
            let a = old.implements.iter().any(|x| x == tr);
            let b = new.implements.iter().any(|x| x == tr);
            if a && !b {
                self.gate(path, true, Finding::new(&p, format!("lost {tr}")), true);
            } else if !a && b {
                self.gate(
                    path,
                    false,
                    Finding::new(&p, format!("implemented {tr}")),
                    false,
                );
            }
        }
        for tr in ["Copy", "Drop"] {
            let a = old.derives.iter().any(|x| x == tr) || (tr == "Drop" && old.drop.is_some());
            let b = new.derives.iter().any(|x| x == tr) || (tr == "Drop" && new.drop.is_some());
            if a && !b {
                self.gate(path, true, Finding::new(&p, format!("lost {tr}")), true);
            } else if !a && b {
                self.gate(path, false, Finding::new(&p, format!("gained {tr}")), false);
            }
        }
        if old.is_send != new.is_send {
            self.gate(
                path,
                true,
                Finding::new(
                    &p,
                    if new.is_send {
                        "gained Send"
                    } else {
                        "lost Send"
                    },
                ),
                !new.is_send,
            );
        }
        if old.is_sync != new.is_sync {
            self.gate(
                path,
                true,
                Finding::new(
                    &p,
                    if new.is_sync {
                        "gained Sync"
                    } else {
                        "lost Sync"
                    },
                ),
                !new.is_sync,
            );
        }
        if old.has_owns != new.has_owns {
            self.gate(
                path,
                true,
                Finding::new(
                    &p,
                    if new.has_owns {
                        "gained owns invariant"
                    } else {
                        "relaxed owns invariant"
                    },
                ),
                new.has_owns,
            );
        }
        for x in new
            .ghosts
            .iter()
            .filter(|x| !old.ghosts.contains(x))
            .chain(new.exposed.iter().filter(|x| !old.exposed.contains(x)))
        {
            self.gate(
                path,
                true,
                Finding::new(&p, format!("added construction constraint {x}")),
                true,
            );
        }
        for x in old
            .ghosts
            .iter()
            .filter(|x| !new.ghosts.contains(x))
            .chain(old.exposed.iter().filter(|x| !new.exposed.contains(x)))
        {
            self.gate(
                path,
                false,
                Finding::new(&p, format!("relaxed construction constraint {x}")),
                false,
            );
        }
        self.fields(path, old, new);
        self.variants(path, old, new);
        self.definition(path);
    }
    fn fields(&mut self, path: &str, old: &Shape, new: &Shape) {
        let p = format!("type {path}");
        let old_map: BTreeMap<_, _> = old.fields.iter().map(|f| (&f.name, f)).collect();
        let new_map: BTreeMap<_, _> = new.fields.iter().map(|f| (&f.name, f)).collect();
        for (name, f) in &old_map {
            match new_map.get(name) {
                None if f.is_public => self.gate(
                    path,
                    true,
                    Finding::new(&p, format!("public field {name} removed")),
                    true,
                ),
                None => {}
                Some(n) if f.is_public && !n.is_public => self.gate(
                    path,
                    true,
                    Finding::new(&p, format!("public field {name} became private")),
                    true,
                ),
                Some(n) if f.is_public && f.ty != n.ty => self.gate(
                    path,
                    true,
                    Finding::new(&p, format!("public field {name} type changed")),
                    true,
                ),
                _ => {}
            }
        }
        let all_public = old.fields.iter().all(|f| f.is_public);
        for (name, f) in &new_map {
            if !old_map.contains_key(name) && f.is_public && all_public {
                self.gate(
                    path,
                    false,
                    Finding::new(&p, format!("public field {name} added")),
                    true,
                );
            }
        }
        if old.reprs.iter().any(|x| x == "C") && new.reprs.iter().any(|x| x == "C") {
            let a: Vec<_> = old
                .fields
                .iter()
                .filter(|f| f.is_public)
                .map(|f| &f.name)
                .collect();
            let b: Vec<_> = new
                .fields
                .iter()
                .filter(|f| f.is_public)
                .map(|f| &f.name)
                .collect();
            if a != b && a.iter().all(|x| b.contains(x)) && b.iter().all(|x| a.contains(x)) {
                self.gate(
                    path,
                    true,
                    Finding::new(&p, "repr(C) public field order changed"),
                    true,
                );
            }
        }
    }
    fn variants(&mut self, path: &str, old: &Shape, new: &Shape) {
        let (Some(a), Some(b)) = (&old.variants, &new.variants) else {
            return;
        };
        let p = format!("type {path}");
        let am: BTreeMap<_, _> = a.iter().map(|v| (&v.name, v)).collect();
        let bm: BTreeMap<_, _> = b.iter().map(|v| (&v.name, v)).collect();
        for (name, v) in &am {
            match bm.get(name) {
                None => self.gate(
                    path,
                    true,
                    Finding::new(&p, format!("enum variant {name} removed")),
                    true,
                ),
                Some(n) if v.form != n.form || !fields_equal(&v.fields, &n.fields) => self.gate(
                    path,
                    true,
                    Finding::new(&p, format!("enum variant {name} changed")),
                    true,
                ),
                _ => {}
            }
        }
        for name in bm.keys().filter(|x| !am.contains_key(*x)) {
            self.gate(
                path,
                false,
                Finding::new(&p, format!("enum variant {name} added")),
                true,
            );
        }
    }
    fn definition(&mut self, path: &str) {
        let (Some(a), Some(b)) = (
            self.old.program.definitions.get(path),
            self.new.program.definitions.get(path),
        ) else {
            return;
        };
        if a.repr.discriminants != b.repr.discriminants {
            self.gate(
                path,
                true,
                Finding::new(format!("type {path}"), "enum discriminant changed"),
                true,
            );
        }
        if a.generics != b.generics || a.variants != b.variants {
            self.gate(
                path,
                true,
                Finding::new(format!("type {path}"), "MIR definition fields changed"),
                true,
            );
        }
    }
    fn impls(&mut self) {
        let old: BTreeMap<_, _> = self
            .old
            .interface
            .impls
            .iter()
            .filter(|x| is_conversion(x))
            .map(|x| (key_impl(x), x))
            .collect();
        let new: BTreeMap<_, _> = self
            .new
            .interface
            .impls
            .iter()
            .filter(|x| is_conversion(x))
            .map(|x| (key_impl(x), x))
            .collect();
        for (key, item) in old.iter().filter(|(key, _)| !new.contains_key(*key)) {
            self.impl_finding(
                key,
                item,
                true,
                "From/TryFrom implementation removed or tightened",
            );
        }
        for (key, item) in new.iter().filter(|(key, _)| !old.contains_key(*key)) {
            self.impl_finding(key, item, false, "From/TryFrom implementation added");
        }
    }
    fn impl_finding(&mut self, key: &str, item: &Impl, old: bool, reason: &str) {
        let selected = self.filter.is_none()
            || std::iter::once(&item.ty)
                .chain(item.arguments.iter())
                .flat_map(type_paths)
                .any(|path| self.selected(&path, old));
        let finding = Finding::new(format!("impl {key}"), reason);
        if selected {
            if reason.ends_with("added") {
                self.report.additions.push(finding);
            } else {
                self.report.breaks.push(finding);
            }
        } else if !self
            .report
            .notes
            .iter()
            .any(|note| note == &format!("impl {key}: change is outside the selected exports"))
        {
            self.report.notes.push(format!(
                "impl {key}: change is outside the selected exports"
            ));
        }
    }
    fn imports(&mut self) {
        for (path, old) in &self.old.interface.imports {
            match self.new.interface.imports.get(path) {
                None => self.gate(
                    path,
                    true,
                    Finding::new(format!("import {path}"), "foreign import removed"),
                    false,
                ),
                Some(new) if old != new => self.gate(
                    path,
                    true,
                    Finding::new(format!("import {path}"), "foreign import signature changed"),
                    true,
                ),
                _ => {}
            }
        }
        for path in self
            .new
            .interface
            .imports
            .keys()
            .filter(|p| !self.old.interface.imports.contains_key(*p))
        {
            self.gate(
                path,
                false,
                Finding::new(format!("import {path}"), "unsafe foreign import added"),
                true,
            );
        }
    }
    fn targets(&mut self) {
        for (crate_name, old) in &self.old.interface.targets {
            let new = self.new.interface.targets.get(crate_name);
            for target in old {
                if !new.is_some_and(|x| x.contains(target)) {
                    self.report.breaks.push(Finding::new(
                        format!("target {crate_name}/{target}"),
                        "target removed",
                    ));
                }
            }
        }
        for (crate_name, new) in &self.new.interface.targets {
            let old = self.old.interface.targets.get(crate_name);
            for target in new {
                if !old.is_some_and(|x| x.contains(target)) {
                    self.report.additions.push(Finding::new(
                        format!("target {crate_name}/{target}"),
                        "target added",
                    ));
                }
            }
        }
    }
    fn exports(&mut self) {
        let Some(filter) = self.filter else { return };
        let old: BTreeSet<_> = filter.exports.iter().collect();
        let new: BTreeSet<_> = filter.exports.iter().collect();
        for x in old.difference(&new) {
            self.report
                .breaks
                .push(Finding::new(format!("export {x}"), "export removed"));
        }
        for x in new.difference(&old) {
            self.report
                .additions
                .push(Finding::new(format!("export {x}"), "export added"));
        }
        for x in &filter.refused {
            if filter.exports.contains(x) {
                self.report.breaks.push(Finding::new(
                    format!("ffi export {x}"),
                    "export was refused",
                ));
            }
        }
    }
}

/// Compare snapshots while also comparing the old and new manifest export lists.
pub fn diff_with_export_lists(
    old: &Package,
    new: &Package,
    old_exports: &[String],
    new_exports: &[String],
    old_refused: &[String],
    new_refused: &[String],
) -> Report {
    let filter =
        ExportFilter::new(new_exports.iter().cloned()).with_refused(new_refused.iter().cloned());
    let mut report = compare(old, new, Some(&filter));
    let old_set: BTreeSet<_> = old_exports.iter().collect();
    let new_set: BTreeSet<_> = new_exports.iter().collect();
    for path in old_set.difference(&new_set) {
        report
            .breaks
            .push(Finding::new(format!("export {path}"), "export removed"));
    }
    for path in new_set.difference(&old_set) {
        report
            .additions
            .push(Finding::new(format!("export {path}"), "export added"));
    }
    for path in new_refused
        .iter()
        .filter(|path| !old_refused.contains(path) && new_set.contains(path))
    {
        report.breaks.push(Finding::new(
            format!("ffi export {path}"),
            "export was refused",
        ));
    }
    report.finish()
}

fn type_paths(ty: &Type) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(path) = ty.path() {
        out.push(path.to_owned());
    }
    for part in ty.parts() {
        out.extend(type_paths(part));
    }
    out
}
fn fields_equal(a: &[rattle_ir::interface::Field], b: &[rattle_ir::interface::Field]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.is_public == y.is_public && x.name == y.name && x.ty == y.ty)
}

fn signature_types(sig: &Signature) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |t: &Type| out.extend(type_paths(t));
    if let Some(t) = &sig.receiver {
        add(t)
    }
    for p in &sig.parameters {
        add(&p.ty)
    }
    add(&sig.result);
    out
}
fn is_conversion(it: &Impl) -> bool {
    it.trait_name.ends_with("::From")
        || it.trait_name.ends_with("::TryFrom")
        || it.trait_name == "From"
        || it.trait_name == "TryFrom"
}
fn key_impl(it: &Impl) -> String {
    format!("{} for {:?}<{:?}>", it.trait_name, it.ty, it.arguments)
}
fn clauses(path: &str, old: &[String], new: &[String], mut emit: impl FnMut(Finding, bool)) {
    let parse = |x: &String| {
        let star = x.ends_with('*');
        (x.trim_end_matches('*').to_owned(), star)
    };
    let a: BTreeMap<_, _> = old.iter().map(parse).collect();
    let b: BTreeMap<_, _> = new.iter().map(parse).collect();
    for (k, star) in &a {
        if let Some(nstar) = b.get(k) {
            if star != nstar {
                emit(
                    Finding::new(path, format!("clause {k} changed starred form")),
                    true,
                )
            }
        } else {
            let promise = matches!(k.as_str(), "ensures" | "total_if" | "panics_only_if");
            emit(Finding::new(path, format!("clause {k} removed")), promise);
        }
    }
    for k in b.keys().filter(|k| !a.contains_key(*k)) {
        let promise = matches!(k.as_str(), "ensures" | "total_if" | "panics_only_if");
        emit(Finding::new(path, format!("clause {k} added")), !promise);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rattle_ir::interface::{self, Field, Shape, Signature};
    use rattle_ir::syntax::{Definition, Program, Repr};

    fn package() -> Package {
        Package {
            program: Program::default(),
            interface: interface::Interface {
                name: "demo".into(),
                ..Default::default()
            },
        }
    }
    fn function(total: bool) -> Signature {
        Signature {
            clauses: vec![],
            docs: vec!["docs".into()],
            generics: vec![],
            is_total: total,
            is_unsafe: false,
            lifetimes: vec![],
            owner: None,
            parameters: vec![],
            receiver: None,
            result: Type::Unit,
            source: vec![],
        }
    }
    fn shape() -> Shape {
        Shape {
            derives: vec![],
            docs: vec![],
            drop: None,
            exposed: vec![],
            fields: vec![],
            generics: vec![],
            ghosts: vec![],
            has_owns: false,
            implements: vec![],
            is_send: true,
            is_sync: true,
            lifetimes: vec![],
            reprs: vec![],
            variants: None,
        }
    }
    #[test]
    fn committed_package_self_diff_smoke() {
        let mut root = std::env::current_dir().expect("current directory");
        while !root.join("rattle/boundary/mir/rpkg.sha256").is_file() {
            let Some(parent) = root.parent() else { return };
            root = parent.to_owned();
        }
        let package =
            rattle_ir::proof::package(&root.join("rattle/boundary")).expect("committed package");
        let report = diff(&package, &package);
        assert_eq!(report.level, Level::None);
        assert!(report.breaks.is_empty() && report.additions.is_empty());
    }

    #[test]
    fn self_diff_is_none() {
        let p = package();
        let r = diff(&p, &p);
        assert_eq!(r.level, Level::None);
        assert!(r.breaks.is_empty());
        assert_eq!(r.unchecked.len(), 6);
    }
    #[test]
    fn function_rules() {
        let mut a = package();
        let mut b = package();
        a.interface
            .functions
            .insert("demo::f".into(), function(true));
        b.interface
            .functions
            .insert("demo::f".into(), function(false));
        let r = diff(&a, &b);
        assert_eq!(r.level, Level::Breaking);
        assert!(r.breaks.iter().any(|x| x.reason.contains("totality")));
    }
    #[test]
    fn clauses_are_directional_and_star_is_breaking() {
        let mut a = package();
        let mut b = package();
        let mut x = function(true);
        let mut y = function(true);
        x.clauses = vec!["requires".into(), "ensures".into()];
        y.clauses = vec!["requires*".into(), "ensures".into(), "where".into()];
        a.interface.functions.insert("f".into(), x);
        b.interface.functions.insert("f".into(), y);
        let r = diff(&a, &b);
        assert!(r.breaks.iter().any(|x| x.reason.contains("starred")));
        assert!(r.breaks.iter().any(|x| x.reason.contains("where")));
    }
    #[test]
    fn type_fields_and_traits() {
        let mut a = package();
        let mut b = package();
        let mut old = shape();
        let mut new = shape();
        old.fields = vec![Field {
            docs: vec![],
            is_public: true,
            name: "x".into(),
            ty: Type::Unit,
        }];
        new.fields = vec![];
        old.implements = vec!["Clone".into()];
        a.interface.types.insert("T".into(), old);
        b.interface.types.insert("T".into(), new);
        let r = diff(&a, &b);
        assert!(r.breaks.iter().any(|x| x.reason.contains("field")));
        assert!(r.breaks.iter().any(|x| x.reason.contains("Clone")));
    }
    #[test]
    fn enum_discriminants_are_from_program() {
        let mut a = package();
        let mut b = package();
        a.interface.types.insert(
            "E".into(),
            Shape {
                variants: Some(vec![]),
                ..shape()
            },
        );
        b.interface.types.insert(
            "E".into(),
            Shape {
                variants: Some(vec![]),
                ..shape()
            },
        );
        let d = Definition {
            generics: Default::default(),
            variants: vec![],
            repr: Repr {
                discriminants: vec![1],
                ..Default::default()
            },
        };
        a.program.definitions.insert("E".into(), d.clone());
        let mut d2 = d;
        d2.repr.discriminants = vec![2];
        b.program.definitions.insert("E".into(), d2);
        let r = diff(&a, &b);
        assert!(r.breaks.iter().any(|x| x.reason.contains("discriminant")));
    }
    #[test]
    fn scope_puts_internal_changes_in_notes() {
        let mut a = package();
        let mut b = package();
        a.interface
            .functions
            .insert("internal".into(), function(true));
        b.interface
            .functions
            .insert("internal".into(), function(false));
        let filter = ExportFilter::new(["public"]);
        let r = compare(&a, &b, Some(&filter));
        assert!(r.breaks.is_empty());
        assert!(!r.notes.is_empty());
    }
    #[test]
    fn export_list_changes_are_reported() {
        let p = package();
        let r = diff_with_export_lists(
            &p,
            &p,
            &["old".into()],
            &["new".into()],
            &[],
            &["new".into()],
        );
        assert!(r.breaks.iter().any(|x| x.reason.contains("removed")));
        assert!(r.breaks.iter().any(|x| x.reason.contains("refused")));
        assert!(r.additions.iter().any(|x| x.reason.contains("added")));
    }
}
