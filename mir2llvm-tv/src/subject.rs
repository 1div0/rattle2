//! MIR to check the translation of: a crate's, or that of a file.

use crate::llvm;
use crate::module::{Module, Report};
use mir2llvm::web::{Description, Source as WebSource};
use mir2llvm::{Binding, Facts, Options, Request, Target};
use rattle_ir::interface::Interface;
use rattle_ir::pkg::Package;
use rattle_ir::syntax::Program;
use rattle_ir::types::{Type, Types};
use rattle_lower::lines::Lines;
use std::path::Path;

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
}

impl Subject {
    /// Reads a crate's folder, without those of its exports that have no translation for this target.
    pub fn of_crate(
        folder: &Path,
        target: Target,
        untranslated: &[String],
    ) -> Result<Subject, String> {
        Self::of_crate_kind(folder, target, untranslated, false, &[])
    }

    /// Reads a crate for the wasm32 web boundary.  The coverage file selects
    /// this mode, so web packages do not need a second manifest section.
    pub fn of_web_crate(folder: &Path, untranslated: &[String]) -> Result<Subject, String> {
        Self::of_web_crate_exports(folder, untranslated, &[])
    }

    pub fn of_web_crate_exports(
        folder: &Path,
        untranslated: &[String],
        selected: &[String],
    ) -> Result<Subject, String> {
        Self::of_crate_kind(folder, Target::Wasm32, untranslated, true, selected)
    }

    fn of_crate_kind(
        folder: &Path,
        target: Target,
        untranslated: &[String],
        forced_web: bool,
        selected: &[String],
    ) -> Result<Subject, String> {
        let path = folder.join("snek.toml");
        let text = std::fs::read_to_string(&path).map_err(|it| format!("{path:?}: {it}"))?;
        let manifest: toml::Table = text.parse().map_err(|it| format!("{path:?}: {it}"))?;
        let c = manifest.get("c").and_then(|it| it.as_table());
        let rs = manifest.get("rs").and_then(|it| it.as_table());
        let is_web = forced_web
            || manifest
                .get("web")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false);
        let mut binding = c.map(parse_binding).transpose()?;
        let mut exports: Vec<String> = if selected.is_empty() {
            match &binding {
                Some(binding) => binding.exports.keys().cloned().collect(),
                None => list(rs.ok_or("the crate has no [rs]")?, "exports")?,
            }
        } else {
            selected.to_vec()
        };
        let stand_ins = rs
            .and_then(|it| it.get("stand-ins"))
            .and_then(|it| it.as_table());
        if exports.is_empty() {
            return Err("the crate exports nothing".into());
        }
        if is_web && binding.is_some() {
            return Err("a web subject cannot have a C binding".into());
        }
        let Package { program, interface } = rattle_ir::proof::package(folder)?;
        for it in untranslated {
            if let Some(index) = exports.iter().position(|own| own == it) {
                exports.remove(index);
            } else if selected.is_empty() {
                return Err(format!("{it} isn't an export"));
            }
        }
        let web = is_web
            .then(|| WebSource::read(folder, exports.clone()))
            .transpose()?;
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
            binding: binding.take(),
            web,
        };
        if !is_web {
            for it in untranslated {
                if own.translate(std::slice::from_ref(it)).is_ok() {
                    return Err(format!(
                        "{it} has a translation now, so take it off the list"
                    ));
                }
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
            let web = mir2llvm::web::translate(source, &options)?;
            validate_description(&self.program, &web.description)?;
            return walk_web(
                &self.program,
                &web.module.text,
                &self.exports,
                &web.description,
            );
        }
        let module = self.translate(&self.exports).map_err(|why| {
            let is_wrong = |it: &&String| self.translate(std::slice::from_ref(it)).is_err();
            let wrong: Vec<&String> = self.exports.iter().filter(is_wrong).collect();
            format!("{why}\nthese exports have no translation: {wrong:?}")
        })?;
        if self.binding.is_some() {
            return walk_c(&self.program, &module, &self.exports);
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

fn walk_c(program: &Program, module: &str, exports: &[String]) -> Result<Vec<Report>, String> {
    let module = llvm::parse(module)?;
    Ok(Module::new(Types::new(program), &module).check_c(exports))
}

fn walk_web(
    program: &Program,
    module: &str,
    exports: &[String],
    description: &Description,
) -> Result<Vec<Report>, String> {
    let parsed = llvm::parse(module)?;
    let mut checker = Module::new(Types::new(program), &parsed);
    let mut reports = checker.check_web(exports, description);
    // The wrapper walk queues the same internal functions as the ordinary
    // checker.  `check_web` also reports every internal function that was not
    // reached, keeping coverage accounting unchanged.
    reports.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(reports)
}

/// Cross-check the serialized web metadata with the independent 32-bit
/// layout calculator.  The web emitter supplies the type names in the
/// otherwise skipped `names` field specifically so consumers can perform this
/// check without importing its layout implementation.
fn validate_description(program: &Program, description: &Description) -> Result<(), String> {
    let mut types = Types::new(program);
    // `Types` interns lazily.  Seed it from every web export signature before
    // resolving the description names, including all nested named fields.
    for function in &description.functions {
        types.signature(&function.path, &[])?;
    }
    if description.types.len() != description.names.len()
        || description.layouts.len() != description.names.len()
    {
        return Err("web description type, name and layout counts differ".into());
    }
    let mut layouts = crate::layout::Layouts::new(4);
    for (index, name) in description.names.iter().enumerate() {
        let id = find_type(&mut types, name)?
            .ok_or_else(|| format!("web description type {index} `{name}` is not in MIR"))?;
        let shape = layouts.of(&mut types, id)?;
        let written = description
            .layouts
            .get(index)
            .ok_or_else(|| format!("web description has no layout {index}"))?;
        let tag = (shape.tag.1 > 0).then_some(shape.tag);
        let untagged = (shape.tag.1 > 0).then_some(shape.untagged).flatten();
        if written.size != shape.size
            || written.align != shape.align
            || written.word
                != matches!(
                    types.get(id),
                    rattle_ir::types::Type::Usize | rattle_ir::types::Type::Isize
                )
            || written.tag != tag
            || written.untagged != untagged
        {
            return Err(format!(
                "web description layout {index} `{name}` differs from MIR"
            ));
        }
        let expected = list_offsets(&mut types, &mut layouts, id, written.list.len())?;
        if expected != written.list {
            return Err(format!(
                "web description list offsets {index} `{name}` differ from MIR"
            ));
        }
        let variants = description_variant_members(&description.types[index]);
        if !variants.is_empty() {
            if variants.len() != shape.offsets.len() {
                return Err(format!(
                    "web description variants {index} `{name}` differ from MIR"
                ));
            }
            for (variant, (members, offsets)) in variants.iter().zip(&shape.offsets).enumerate() {
                if members.len() != offsets.len()
                    || members
                        .iter()
                        .zip(offsets)
                        .any(|(member, offset)| member.at != *offset)
                {
                    return Err(format!(
                        "web description field offsets {index} `{name}` variant {variant} differ from MIR"
                    ));
                }
                let expected_tag = shape
                    .tags
                    .get(variant)
                    .copied()
                    .flatten()
                    .map(|tag| signed_tag(tag, shape.tag.1));
                if members_tag(&description.types[index], variant) != expected_tag {
                    return Err(format!(
                        "web description variant tag {index} `{name}` variant {variant} differs from MIR"
                    ));
                }
            }
        }
    }
    for (index, memory) in description.memories.iter().enumerate() {
        let layout = description
            .layouts
            .get(memory.of)
            .ok_or_else(|| format!("web memory {index} names missing type {}", memory.of))?;
        let of = description
            .names
            .get(memory.of)
            .ok_or_else(|| format!("web memory {index} names missing type {}", memory.of))?;
        let id = find_type(&mut types, of)?
            .ok_or_else(|| format!("web memory {index} type `{of}` is not in MIR"))?;
        let shape = layouts.of(&mut types, id)?;
        let expected = (shape.size > 0).then_some(shape.size);
        if memory.linear != expected || layout.size != shape.size {
            return Err(format!("web memory {index} stride differs from MIR"));
        }
    }
    Ok(())
}

fn description_variant_members(it: &mir2llvm::web::Is) -> Vec<&Vec<mir2llvm::web::Member>> {
    match it {
        mir2llvm::web::Is::Struct(variant) => vec![&variant.members],
        mir2llvm::web::Is::Enum(variants) => variants.iter().map(|it| &it.members).collect(),
        _ => Vec::new(),
    }
}

fn members_tag(it: &mir2llvm::web::Is, index: usize) -> Option<i64> {
    match it {
        mir2llvm::web::Is::Struct(variant) if index == 0 => variant.tag,
        mir2llvm::web::Is::Enum(variants) => variants.get(index).and_then(|it| it.tag),
        _ => None,
    }
}

fn signed_tag(tag: u128, bytes: u64) -> i64 {
    let bits = bytes.min(8) * 8;
    if bits == 0 {
        return 0;
    }
    let mask = (1u128 << bits) - 1;
    let value = tag & mask;
    let sign = 1u128 << (bits - 1);
    if value & sign != 0 {
        (value as i128 - (1i128 << bits)) as i64
    } else {
        value as i64
    }
}

fn list_offsets(
    types: &mut Types,
    layouts: &mut crate::layout::Layouts,
    root: rattle_ir::types::Id,
    count: usize,
) -> Result<Vec<u64>, String> {
    if count == 0 {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    let mut open = vec![(root, 0u64)];
    while let Some((id, at)) = open.pop() {
        let shape = layouts.of(types, id)?;
        match types.get(id).clone() {
            Type::NonNull if found.is_empty() => found.push(at),
            Type::Usize if !found.is_empty() => found.push(at),
            Type::Named(name, arguments) if types.variants(&name, &arguments)?.len() == 1 => {
                let fields = types.variants(&name, &arguments)?.remove(0);
                let offsets = shape.offsets.first().ok_or("a struct has no offsets")?;
                if fields.len() != offsets.len() {
                    return Err(format!("{} has inconsistent fields", types.name(id)));
                }
                for (field, offset) in fields.into_iter().zip(offsets).rev() {
                    open.push((field, at + *offset));
                }
            }
            _ => break,
        }
    }
    let expected_size = (count as u64).saturating_mul(4);
    if found.len() == count && shape_size(layouts, types, root)? == expected_size {
        Ok(found)
    } else {
        Err(format!(
            "{} isn't a list of {count} 32-bit words",
            types.name(root)
        ))
    }
}

fn shape_size(
    layouts: &mut crate::layout::Layouts,
    types: &mut Types,
    id: rattle_ir::types::Id,
) -> Result<u64, String> {
    Ok(layouts.of(types, id)?.size)
}

fn find_type(types: &mut Types<'_>, name: &str) -> Result<Option<rattle_ir::types::Id>, String> {
    if name.starts_with('&') {
        return Ok(Some(types.intern(Type::RawPointer)));
    }
    for index in 0..10_000 {
        let Some(id) = types.nth(index) else { break };
        if matches_type_name(types, id, name)? {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

fn matches_type_name(
    types: &mut Types<'_>,
    id: rattle_ir::types::Id,
    name: &str,
) -> Result<bool, String> {
    if name == "()" {
        return Ok(matches!(types.get(id), Type::Unit));
    }
    let actual = types.name(id);
    let normalized = name
        .replace("String", "std::string::String")
        .replace("Vec<", "alloc::vec::Vec<")
        .replace("Option<", "core::option::Option<")
        .replace("Result<", "core::result::Result<");
    if actual == name || actual == normalized || name == "str" && actual == "core::str::RefStr" {
        return Ok(true);
    }
    let Type::Named(path, arguments) = types.get(id).clone() else {
        return Ok(false);
    };
    let outer = |prefix: &str| {
        name.strip_prefix(prefix)
            .and_then(|it| it.strip_suffix('>'))
    };
    if let Some(inner) = outer("Vec<") {
        return if path == "alloc::vec::Vec" {
            arguments
                .first()
                .map_or(Ok(false), |it| matches_type_name(types, *it, inner))
        } else {
            Ok(false)
        };
    }
    if let Some(inner) = name.strip_prefix('[').and_then(|it| it.strip_suffix(']')) {
        let (mutable, inner) = inner
            .strip_prefix("mut ")
            .map_or((false, inner), |it| (true, it));
        return if path
            == if mutable {
                "core::slice::MutSlice"
            } else {
                "core::slice::RefSlice"
            } {
            arguments
                .first()
                .map_or(Ok(false), |it| matches_type_name(types, *it, inner))
        } else {
            Ok(false)
        };
    }
    if let Some(inner) = outer("Option<") {
        return if path == "core::option::Option" {
            arguments
                .first()
                .map_or(Ok(false), |it| matches_type_name(types, *it, inner))
        } else {
            Ok(false)
        };
    }
    if let Some(inner) = outer("Result<") {
        let parts = split_type_parts(inner);
        return Ok(path == "core::result::Result"
            && parts.len() == 2
            && arguments.len() >= 2
            && matches_type_name(types, arguments[0], &parts[0])?
            && matches_type_name(types, arguments[1], &parts[1])?);
    }
    if let Some(inner) = name.strip_prefix('(').and_then(|it| it.strip_suffix(')')) {
        let parts = split_type_parts(inner);
        if let Ok(variants) = types.variants(&path, &arguments) {
            let fields = variants.first().cloned().unwrap_or_default();
            if fields.len() != parts.len() {
                return Ok(false);
            }
            for (&field, part) in fields.iter().zip(parts) {
                if !matches_type_name(types, field, &part)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
    }
    Ok(false)
}

fn split_type_parts(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0;
    for (index, byte) in text.bytes().enumerate() {
        match byte {
            b'<' | b'(' => depth += 1,
            b'>' | b')' => depth -= 1,
            b',' if depth == 0 => {
                parts.push(text[start..index].trim().to_owned());
                start = index + 1;
            }
            _ => {}
        }
    }
    if start < text.len() {
        parts.push(text[start..].trim().to_owned());
    }
    parts
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
mod controls {
    use super::*;
    use crate::module::Outcome;

    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .into()
    }

    fn c_module() -> (Subject, String) {
        let subject =
            Subject::of_crate(&root().join("rattle/c_abi_models"), Target::LinuxX64, &[]).unwrap();
        let module = subject.translate(&subject.exports).unwrap();
        (subject, module)
    }

    fn c_fails(subject: &Subject, module: &str, path: &str, reason: &str) {
        let reports = walk_c(&subject.program, module, &subject.exports).unwrap();
        assert!(
            reports.iter().any(|it| it.path.contains(path)
                && matches!(&it.outcome, Outcome::Failed(why, _) if why.contains(reason))),
            "{path} did not fail for {reason}: {reports:?}"
        );
    }

    #[test]
    fn catches_null_slice_without_nonzero_guard() {
        let (subject, module) = c_module();
        let wrong = module.replacen("icmp ne i64 %a1, 0", "icmp ne i64 %a1, 1", 1);
        c_fails(
            &subject,
            &wrong,
            "c_abi::nth",
            "null and nonzero-length guard",
        );
    }

    #[test]
    fn catches_flipped_scalar_extension() {
        let (subject, module) = c_module();
        let wrong = module.replacen("i8 signext %a1", "i8 zeroext %a1", 1);
        c_fails(&subject, &wrong, "c_abi::picked", "wrong scalar extension");
    }

    #[test]
    fn catches_mispacked_sret() {
        let (subject, module) = c_module();
        let wrong = module.replacen(
            "define void @c_abi_moved(ptr sret([24 x i8])",
            "define void @c_abi_moved(ptr sret([0 x i8])",
            1,
        );
        c_fails(&subject, &wrong, "c_abi::moved", "sret size");
    }

    #[test]
    fn catches_mispacked_aggregate_offset() {
        let (subject, module) = c_module();
        let wrong = module.replacen(
            "getelementptr i8, ptr %a1, i64 16",
            "getelementptr i8, ptr %a1, i64 8",
            1,
        );
        c_fails(&subject, &wrong, "c_abi::moved", "another field offset");
    }

    fn web_subject() -> Subject {
        Subject::of_web_crate_exports(&root().join("rattle/moq_auth"), &[], &[]).unwrap()
    }

    fn web_parts(subject: &Subject) -> mir2llvm::web::Web {
        let source = subject.web.as_ref().unwrap();
        let options = Options {
            target: Target::Wasm32,
            facts: Facts::default(),
            ..Options::default()
        };
        mir2llvm::web::translate(source, &options).unwrap()
    }

    #[test]
    fn catches_wrong_web_description_size() {
        let subject = web_subject();
        let mut web = web_parts(&subject);
        let index = web
            .description
            .layouts
            .iter()
            .position(|it| it.size > 0)
            .unwrap();
        web.description.layouts[index].size += 1;
        let error = validate_description(&subject.program, &web.description).unwrap_err();
        assert!(error.contains("differs from MIR"), "{error}");
    }

    #[test]
    fn catches_wrong_web_field_offset_and_tag() {
        let subject = web_subject();
        let mut web = web_parts(&subject);
        let mut changed = false;
        for own in &mut web.description.types {
            let variants = match own {
                mir2llvm::web::Is::Struct(it) => std::slice::from_mut(it),
                mir2llvm::web::Is::Enum(it) => it.as_mut_slice(),
                _ => continue,
            };
            for variant in variants {
                if let Some(member) = variant.members.first_mut() {
                    member.at += 1;
                    changed = true;
                    break;
                }
                if let Some(tag) = variant.tag.as_mut() {
                    *tag += 1;
                    changed = true;
                    break;
                }
            }
            if changed {
                break;
            }
        }
        assert!(changed, "web description has no field or tag to mutate");
        let error = validate_description(&subject.program, &web.description).unwrap_err();
        assert!(
            error.contains("offsets") || error.contains("tag"),
            "{error}"
        );
    }

    #[test]
    fn catches_wrong_web_wrapper_call() {
        let subject = web_subject();
        let web = web_parts(&subject);
        let mut wrong = web.module.text.clone();
        let shell = wrong
            .find("define ")
            .and_then(|at| {
                let at = wrong[at..].find("\"web ").map(|offset| at + offset)?;
                wrong[at..].find("call fastcc").map(|offset| at + offset)
            })
            .unwrap();
        wrong.replace_range(shell..shell + "call fastcc".len(), "call");
        let reports =
            walk_web(&subject.program, &wrong, &subject.exports, &web.description).unwrap();
        assert!(
            reports.iter().any(
                |it| matches!(&it.outcome, Outcome::Failed(why, _) if why.contains("fastcc calls"))
            ),
            "{reports:?}"
        );
    }
}
