//! MIR to check the translation of: a crate's, or that of a file.

use crate::llvm;
use crate::module::{Module, Report};
use mir2llvm::web::{Description, Source as WebSource};
use mir2llvm::{Binding, Facts, Options, Request, Target};
use rattle_ir::interface::Interface;
use rattle_ir::pkg::Package;
use rattle_ir::syntax::{Format, Int, Program};
use rattle_ir::types::{Type, Types};
use rattle_lower::lines::Lines;
use std::collections::HashSet;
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
            return walk_c(
                &self.program,
                &module,
                &self.exports,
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
    exports: &[String],
    binding: &Binding,
) -> Result<Vec<Report>, String> {
    let module = llvm::parse(module)?;
    Ok(Module::new(Types::new(program), &module).check_c(
        exports,
        &binding.exports,
        &binding.imports,
    ))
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
    let mut seeded = Vec::new();
    for function in &description.functions {
        let (parameters, result) = types.signature(&function.path, &[])?;
        seeded.extend(parameters);
        seeded.push(result);
    }
    let mut seen = HashSet::new();
    for id in seeded {
        seed_type(&mut types, id, &mut seen)?;
    }
    if description.types.len() != description.names.len()
        || description.layouts.len() != description.names.len()
    {
        return Err("web description type, name and layout counts differ".into());
    }
    let mut layouts = crate::layout::Layouts::new(4);
    let mut ids = Vec::with_capacity(description.names.len());
    for (index, name) in description.names.iter().enumerate() {
        let written = description
            .layouts
            .get(index)
            .ok_or_else(|| format!("web description has no layout {index}"))?;
        let id = find_type_for_layout(
            &mut types,
            &mut layouts,
            name,
            written,
            &description.types[index],
        )?
        .ok_or_else(|| format!("web description type {index} `{name}` is not in MIR"))?;
        ids.push(id);
    }
    for (index, name) in description.names.iter().enumerate() {
        let id = ids[index];
        let written = description
            .layouts
            .get(index)
            .ok_or_else(|| format!("web description has no layout {index}"))?;
        let shape = layouts.of(&mut types, id)?;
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
        let list_count = match &description.types[index] {
            mir2llvm::web::Is::Text(_) | mir2llvm::web::Is::Slice(_) => 2,
            mir2llvm::web::Is::String(_) | mir2llvm::web::Is::Vec(_) => 3,
            _ => 0,
        };
        if written.list.len() != list_count {
            return Err(format!(
                "web description list offsets {index} `{name}` have another count"
            ));
        }
        let expected = list_offsets(&mut types, &mut layouts, id, list_count)?;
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
                let mir_type = types.get(id).clone();
                let fields = match mir_type {
                    Type::Named(path, arguments) => types
                        .variants(&path, &arguments)?
                        .get(variant)
                        .cloned()
                        .ok_or_else(|| {
                            format!(
                                "web description field references missing MIR variant {index} `{name}`"
                            )
                        })?,
                    _ => {
                        return Err(format!(
                            "web description type {index} `{name}` has fields but MIR has no variants"
                        ));
                    }
                };
                if members.len() != offsets.len()
                    || members.len() != fields.len()
                    || members
                        .iter()
                        .zip(offsets)
                        .any(|(member, offset)| member.at != *offset)
                    || members.iter().zip(fields.clone()).any(|(member, field)| {
                        !member_type_matches(
                            &mut types,
                            &mut layouts,
                            &ids,
                            &description.names,
                            member.of,
                            field,
                        )
                    })
                {
                    return Err(format!(
                        "web description field references or offsets {index} `{name}` variant {variant} differ from MIR"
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
    for (index, function) in description.functions.iter().enumerate() {
        let (parameters, result) = types.signature(&function.path, &[]).map_err(|error| {
            format!(
                "web description function {index} `{}`: {error}",
                function.path
            )
        })?;
        if function.parameters.len() != parameters.len() {
            return Err(format!(
                "web description function {index} `{}` has another parameter count",
                function.path
            ));
        }
        if function
            .parameters
            .iter()
            .zip(parameters.clone())
            .any(|(parameter, expected)| ids.get(parameter.of) != Some(&expected))
            || ids.get(function.result) != Some(&result)
        {
            return Err(format!(
                "web description function {index} `{}` references another MIR type",
                function.path
            ));
        }
        for (parameter, expected) in function.parameters.iter().zip(parameters) {
            let is_slice = matches!(
                types.get(expected),
                Type::Named(path, _) if path == "core::slice::RefSlice"
                    || path == "core::slice::MutSlice"
                    || path == "core::str::RefStr"
            );
            match (parameter.lent, is_slice) {
                (None, false) => {}
                (Some(memory), true) => {
                    let memory = description.memories.get(memory).ok_or_else(|| {
                        format!("web function {index} references missing lent memory")
                    })?;
                    let element = match types.get(expected).clone() {
                        Type::Named(path, arguments)
                            if path == "core::slice::RefSlice"
                                || path == "core::slice::MutSlice" =>
                        {
                            arguments.first().copied()
                        }
                        Type::Named(path, _) if path == "core::str::RefStr" => {
                            Some(types.intern(Type::Int(Int::U8)))
                        }
                        _ => None,
                    };
                    if element != ids.get(memory.of).copied()
                        || parameter.is_changed
                            != matches!(
                                types.get(expected),
                                Type::Named(path, _) if path == "core::slice::MutSlice"
                            )
                    {
                        return Err(format!(
                            "web function {index} has another lent memory mapping"
                        ));
                    }
                }
                (Some(_), false) | (None, true) => {
                    return Err(format!(
                        "web function {index} has another lent parameter mapping"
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
        let id = ids
            .get(memory.of)
            .copied()
            .ok_or_else(|| format!("web memory {index} type `{of}` is not in MIR"))?;
        let shape = layouts.of(&mut types, id)?;
        let expected = (shape.size > 0).then_some(shape.size);
        if memory.linear != expected || layout.size != shape.size {
            return Err(format!("web memory {index} stride differs from MIR"));
        }
    }
    for (name, values) in [
        ("opaque", &description.opaque),
        ("private", &description.private),
        ("copy", &description.copy),
        ("borrowed", &description.borrowed),
        ("writable", &description.writable),
    ] {
        if values.iter().any(|it| *it >= ids.len()) {
            return Err(format!("web description {name} references a missing type"));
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

fn seed_type(
    types: &mut Types<'_>,
    id: rattle_ir::types::Id,
    seen: &mut HashSet<rattle_ir::types::Id>,
) -> Result<(), String> {
    if !seen.insert(id) {
        return Ok(());
    }
    match types.get(id).clone() {
        Type::Array(inner, _) | Type::Simd(inner, _) | Type::MaybeUninit(inner) => {
            seed_type(types, inner, seen)?;
        }
        Type::Named(path, arguments) => {
            for argument in arguments.iter().copied() {
                seed_type(types, argument, seen)?;
            }
            for fields in types.variants(&path, &arguments)? {
                for field in fields {
                    seed_type(types, field, seen)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn find_type_for_layout(
    types: &mut Types<'_>,
    layouts: &mut crate::layout::Layouts,
    name: &str,
    expected: &mir2llvm::web::Layout,
    described: &mir2llvm::web::Is,
) -> Result<Option<rattle_ir::types::Id>, String> {
    if name.starts_with('&') {
        return Ok(Some(types.intern(Type::NonNull)));
    }
    let candidates = find_type_candidates(types, name)?;
    if candidates.len() <= 1 {
        return Ok(candidates.into_iter().next());
    }
    let matching: Vec<_> = candidates
        .iter()
        .copied()
        .filter(|id| {
            layouts
                .of(types, *id)
                .is_ok_and(|shape| shape.size == expected.size && shape.align == expected.align)
        })
        .collect();
    let described: Vec<_> = matching
        .iter()
        .copied()
        .filter(|id| description_shape_matches(types, *id, described).unwrap_or(false))
        .collect();
    Ok(described
        .into_iter()
        .next()
        .or_else(|| matching.into_iter().next())
        .or_else(|| candidates.into_iter().next()))
}

fn description_shape_matches(
    types: &mut Types<'_>,
    id: rattle_ir::types::Id,
    described: &mir2llvm::web::Is,
) -> Result<bool, String> {
    let actual = types.get(id).clone();
    let variants = match &actual {
        Type::Named(path, arguments) => types.variants(path, arguments)?,
        _ => Vec::new(),
    };
    Ok(match described {
        mir2llvm::web::Is::Struct(variant) => {
            variants.len() == 1 && variants[0].len() == variant.members.len()
        }
        mir2llvm::web::Is::Enum(all) => {
            variants.len() == all.len()
                && variants
                    .iter()
                    .zip(all)
                    .all(|(fields, variant)| fields.len() == variant.members.len())
        }
        mir2llvm::web::Is::Unit => matches!(actual, Type::Unit),
        mir2llvm::web::Is::Boolean => matches!(actual, Type::Bool),
        mir2llvm::web::Is::Integer(bits, _) => {
            matches!(actual, Type::Usize | Type::Isize)
                || matches!(actual, Type::Int(int) if int.bits() == *bits)
        }
        mir2llvm::web::Is::Reference(_) => matches!(actual, Type::NonNull),
        _ => true,
    })
}

fn member_type_matches(
    types: &mut Types<'_>,
    layouts: &mut crate::layout::Layouts,
    ids: &[rattle_ir::types::Id],
    names: &[String],
    reference: usize,
    field: rattle_ir::types::Id,
) -> bool {
    let Some(&referenced) = ids.get(reference) else {
        return false;
    };
    if referenced == field {
        return true;
    }
    let Some(name) = names.get(reference) else {
        return false;
    };
    if !matches_type_name(types, field, name).unwrap_or(false) {
        return false;
    }
    let left = layouts.of(types, referenced);
    let right = layouts.of(types, field);
    match (left, right) {
        (Ok(left), Ok(right)) => left.size == right.size && left.align == right.align,
        // A generic dependency may have allocator parameters that are
        // intentionally absent from the public web name.  The MIR path and
        // the independently checked field layout still identify it.
        (Err(_), Ok(_)) => true,
        _ => false,
    }
}

fn find_type_candidates(
    types: &mut Types<'_>,
    name: &str,
) -> Result<Vec<rattle_ir::types::Id>, String> {
    let mut found = Vec::new();
    for index in 0..10_000 {
        let Some(id) = types.nth(index) else { break };
        if matches_type_name(types, id, name)? {
            found.push(id);
        }
    }
    if found.is_empty()
        && let Some(id) = intern_missing_name(types, name)?
    {
        found.push(id);
    }
    Ok(found)
}

fn intern_missing_name(
    types: &mut Types<'_>,
    name: &str,
) -> Result<Option<rattle_ir::types::Id>, String> {
    if name.starts_with('&') {
        return Ok(Some(types.intern(Type::NonNull)));
    }
    if name == "str" {
        return Ok(intern_named(types, "core::str::RefStr", Vec::new()));
    }
    let primitive = match name {
        "bool" => Some(Type::Bool),
        "usize" => Some(Type::Usize),
        "isize" => Some(Type::Isize),
        "u8" => Some(Type::Int(Int::U8)),
        "u16" => Some(Type::Int(Int::U16)),
        "u32" => Some(Type::Int(Int::U32)),
        "u64" => Some(Type::Int(Int::U64)),
        "u128" => Some(Type::Int(Int::U128)),
        "i8" => Some(Type::Int(Int::I8)),
        "i16" => Some(Type::Int(Int::I16)),
        "i32" => Some(Type::Int(Int::I32)),
        "i64" => Some(Type::Int(Int::I64)),
        "i128" => Some(Type::Int(Int::I128)),
        "f32" => Some(Type::Float(Format::F32)),
        "f64" => Some(Type::Float(Format::F64)),
        _ => None,
    };
    if let Some(primitive) = primitive {
        return Ok(Some(types.intern(primitive)));
    }
    let generic = |prefix: &str| {
        name.strip_prefix(prefix)
            .and_then(|it| it.strip_suffix('>'))
    };
    if let Some(inner) = generic("Option<") {
        let Some(inner) = find_type_candidates(types, inner)?.into_iter().next() else {
            return Ok(None);
        };
        return Ok(intern_named(types, "core::option::Option", vec![inner]));
    }
    if let Some(inner) = generic("Vec<") {
        let Some(inner) = find_type_candidates(types, inner)?.into_iter().next() else {
            return Ok(None);
        };
        return Ok(intern_named(types, "alloc::vec::Vec", vec![inner]));
    }
    if let Some(inner) = generic("Result<") {
        let parts = split_type_parts(inner);
        if parts.len() != 2 {
            return Ok(None);
        }
        let Some(ok) = find_type_candidates(types, &parts[0])?.into_iter().next() else {
            return Ok(None);
        };
        let Some(error) = find_type_candidates(types, &parts[1])?.into_iter().next() else {
            return Ok(None);
        };
        return Ok(intern_named(types, "core::result::Result", vec![ok, error]));
    }
    if let Some(inner) = name.strip_prefix('[').and_then(|it| it.strip_suffix(']')) {
        let (path, inner) = inner
            .strip_prefix("mut ")
            .map_or(("core::slice::RefSlice", inner), |it| {
                ("core::slice::MutSlice", it)
            });
        let Some(inner) = find_type_candidates(types, inner)?.into_iter().next() else {
            return Ok(None);
        };
        return Ok(intern_named(types, path, vec![inner]));
    }
    if types
        .program
        .definitions
        .get(name)
        .is_some_and(|it| it.generics.parameters == 0)
    {
        return Ok(intern_named(types, name, Vec::new()));
    }
    Ok(None)
}

fn intern_named(
    types: &mut Types<'_>,
    path: &str,
    arguments: Vec<rattle_ir::types::Id>,
) -> Option<rattle_ir::types::Id> {
    if types
        .program
        .definitions
        .get(path)
        .is_some_and(|it| it.generics.parameters != arguments.len())
    {
        return None;
    }
    Some(types.intern(Type::Named(path.into(), arguments)))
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
    // `web::name_of` intentionally omits generic arguments.  Resolve a bare
    // path here, then let the independent layout check select the matching
    // instantiation when several are present.
    if name == path {
        return Ok(true);
    }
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
        let reports = walk_c(
            &subject.program,
            module,
            &subject.exports,
            subject.binding.as_ref().unwrap(),
        )
        .unwrap();
        assert!(
            reports.iter().any(|it| it.path.contains(path)
                && matches!(&it.outcome, Outcome::Failed(why, _) if why.contains(reason))),
            "{path} did not fail for {reason}: {reports:?}"
        );
    }

    fn c_fails_reason(subject: &Subject, module: &str, reason: &str) {
        let reports = walk_c(
            &subject.program,
            module,
            &subject.exports,
            subject.binding.as_ref().unwrap(),
        )
        .unwrap();
        assert!(
            reports.iter().any(|it| {
                matches!(&it.outcome, Outcome::Failed(why, _) if why.contains(reason))
            }),
            "no C export failed for {reason}: {reports:?}"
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
    fn catches_dropped_scalar_extension() {
        let (subject, module) = c_module();
        let wrong = module.replacen("i8 signext %a1", "i8 %a1", 1);
        c_fails(&subject, &wrong, "c_abi::picked", "wrong scalar extension");
    }

    #[test]
    fn catches_flipped_zero_extension() {
        let (subject, module) = c_module();
        let at = module
            .find("zeroext %a")
            .expect("C module has no zeroext export parameter");
        let wrong = format!(
            "{}{}{}",
            &module[..at],
            module[at..].replacen("zeroext", "signext", 1),
            ""
        );
        c_fails_reason(&subject, &wrong, "wrong scalar extension");
    }

    #[test]
    fn catches_dropped_zero_extension() {
        let (subject, module) = c_module();
        let at = module
            .find("zeroext %a")
            .expect("C module has no zeroext export parameter");
        let wrong = format!(
            "{}{}{}",
            &module[..at],
            module[at..].replacen("zeroext", "", 1),
            ""
        );
        c_fails_reason(&subject, &wrong, "wrong scalar extension");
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

    fn wire_web_subject() -> Subject {
        Subject::of_web_crate_exports(&root().join("rattle/moq_wire"), &[], &[]).unwrap()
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
    fn catches_wrong_web_word_stride() {
        let subject = wire_web_subject();
        let mut web = web_parts(&subject);
        let usize = web
            .description
            .names
            .iter()
            .position(|it| it == "usize")
            .expect("web description has no usize type");
        assert_eq!(web.description.layouts[usize].size, 4);
        // A wasm32 usize has a four-byte memory stride.  Eight bytes is the
        // native 64-bit stride and must be rejected by the independent check.
        web.description.layouts[usize].size = 8;
        let error = validate_description(&subject.program, &web.description).unwrap_err();
        assert!(error.contains("layout"), "{error}");
    }

    #[test]
    fn catches_wrong_web_member_reference() {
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
                    member.of = member.of.saturating_add(1);
                    changed = true;
                    break;
                }
            }
            if changed {
                break;
            }
        }
        assert!(changed, "web description has no member to mutate");
        let error = validate_description(&subject.program, &web.description).unwrap_err();
        assert!(error.contains("references"), "{error}");
    }

    #[test]
    fn catches_wrong_web_function_reference() {
        let subject = web_subject();
        let mut web = web_parts(&subject);
        validate_description(&subject.program, &web.description).unwrap();
        let function = web
            .description
            .functions
            .iter_mut()
            .find(|it| !it.parameters.is_empty())
            .expect("web description has no function parameter");
        function.parameters[0].of = function.parameters[0].of.saturating_add(1);
        let error = validate_description(&subject.program, &web.description).unwrap_err();
        assert!(error.contains("function"), "{error}");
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
