//! Types that borrow from another value. What a handle of one has is `ffi_runtime`'s `Kept`: the items that it borrows, and a type of
//! ours for the rest of it. Each call makes the value of the two.

use super::*;

pub(super) struct Retained {
    /// The type of an item of what it borrows.
    pub item: String,
    /// The type `NAME_rest`.
    pub rest: String,
    /// `join_NAME`, which makes the value of its parts, and `split_NAME`, which takes it apart.
    pub parts: String,
}

impl Writer<'_> {
    /// What the glue has of an object that borrows, whose own types and functions begin with `name`.
    pub(super) fn retained(&self, i: usize, name: &str) -> Result<Retained> {
        let object = &self.abi.api.objects[i];
        let path = self.path(&Type::Object(i))?;
        let item = self.item(i)?;
        let is_enum = matches!(object.form, Form::Enum(_));
        let variants: Vec<(String, &[Field])> = match &object.form {
            Form::Struct(all) => vec![(String::new(), all)],
            Form::Enum(all) => (all.iter())
                .map(|it| (format!("::{}", ident(&it.name)), &it.fields[..]))
                .collect(),
            _ => Vec::new(),
        };
        let (mut text, mut join, mut split) = (String::new(), String::new(), String::new());
        for (variant, fields) in &variants {
            let rest: Vec<&Field> = fields.iter().filter(|it| it.ty.is_plain()).collect();
            let lent = fields.iter().find(|it| !it.ty.is_plain());
            let mut declared = Vec::new();
            for it in &rest {
                let public = if is_enum { "" } else { "pub " };
                let own = self.own(&it.ty)?;
                declared.push(format!("{public}{}: {own}", ident(&it.name)));
            }
            let plain: Vec<String> = (rest.iter())
                .map(|it| format!("{}: f_{}", ident(&it.name), it.name))
                .collect();
            let mut whole = plain.clone();
            whole.extend(lent.map(|it| format!("{}: items", ident(&it.name))));
            let of = |all: &[String]| match all.is_empty() {
                true => String::new(),
                false => format!(" {{ {} }}", all.join(", ")),
            };
            let own = variant.trim_start_matches(':');
            let _ = match is_enum {
                true => writeln!(text, "    {own}{},", of(&declared)),
                false => writeln!(text, "    {},", declared.join(",\n    ")),
            };
            // One that borrows nothing leaves the items.
            let (all, none) = (of(&whole), if lent.is_some() { "items" } else { "&[]" });
            let rest = match (is_enum, plain.is_empty()) {
                (false, true) => " {}".to_string(),
                _ => of(&plain),
            };
            let _ = writeln!(
                join,
                "        {name}_rest{variant}{rest} => {path}{variant}{all},"
            );
            let _ = writeln!(
                split,
                "        {path}{variant}{all} => ({name}_rest{variant}{rest}, {none}),"
            );
        }
        if variants.is_empty() {
            let _ = writeln!(
                join,
                "        {name}_rest {{}} => {path}::from_parts(items),"
            );
            let _ = writeln!(
                split,
                "        whole => ({name}_rest {{}}, {path}::into_parts(whole)),"
            );
        }
        let kind = if is_enum { "enum" } else { "struct" };
        let text = text.replace("    ,\n", "");
        Ok(Retained {
            rest: format!(
                "/// All of a `{name}` but what it borrows.\n#[derive(Clone, Drop)]\npub {kind} {name}_rest {{\n{text}}}\n\n"
            ),
            parts: format!(
                "/// The value of its parts.\npub fn join_{name}<'a>(rest: {name}_rest, items: &'a [{item}]) -> {path}<'a> {{\n    match rest {{\n{join}    }}\n}}\n\n\
                 /// The parts of a value.\npub fn split_{name}<'a>(value: {path}<'a>) -> ({name}_rest, &'a [{item}]) {{\n    match value {{\n{split}    }}\n}}\n\n"
            ),
            item,
        })
    }

    /// The type of an item of what an object borrows. Refuses a type that keeps more than one slice, or keeps it where only its crate
    /// can reach.
    pub(super) fn item(&self, i: usize) -> Result<String> {
        let object = &self.abi.api.objects[i];
        let path = object.path.join("::");
        if object.lifetimes != 1 {
            return Err(format!("{path} keeps borrows of more than one lifetime"));
        }
        let variants: Vec<&[Field]> = match &object.form {
            Form::Struct(all) => vec![all],
            Form::Enum(all) => all.iter().map(|it| &it.fields[..]).collect(),
            _ => {
                let item = self.sources.parts.get(&self.source(&Type::Object(i))?);
                return item.cloned().ok_or(format!(
                    "{path} keeps a borrow in a field that isn't public, so nothing outside of its crate makes one again: give it a \
                     `from_parts` and an `into_parts`, and name it in `parts` of its `snek.toml`"
                ));
            }
        };
        let mut item: Option<String> = None;
        for fields in variants {
            let lent: Vec<&Field> = fields.iter().filter(|it| !it.ty.is_plain()).collect();
            let [it] = lent[..] else {
                match lent.is_empty() {
                    true => continue,
                    false => return Err(format!("{path} keeps more than one borrow")),
                }
            };
            let own = match &it.ty {
                Type::Ref(Mutability::Not, it) => match &**it {
                    Type::Slice(i) => match &self.abi.api.objects[*i].form {
                        Form::List(it) => Some(self.own(it)?),
                        _ => None,
                    },
                    _ => None,
                },
                _ => None,
            };
            let own = own.ok_or_else(|| {
                format!(
                    "{path} keeps `{}`, and no handle has a value that keeps other than a slice",
                    it.name
                )
            })?;
            if item.as_ref().is_some_and(|it| *it != own) {
                return Err(format!("{path} keeps slices of more than one type"));
            }
            item = Some(own);
        }
        item.ok_or(format!("{path} keeps no borrow that others see"))
    }
}
