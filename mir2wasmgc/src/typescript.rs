//! Adapt the WasmGC description to the caller's types. Memory layout stays here.

use crate::describe::{Description, Is, Variant};
use snek_ts::{self as ts, Bindings, Type};

fn variant(v: &Variant) -> ts::Variant<'_> {
    ts::Variant {
        tag: &v.name,
        fields: v
            .members
            .iter()
            .map(|m| (m.name.as_deref(), m.of))
            .collect(),
    }
}

/// The types that a caller finds in values of these.
fn within(description: &Description, mut next: Vec<usize>) -> Vec<bool> {
    let mut found = vec![false; description.types.len()];
    while let Some(i) = next.pop() {
        if std::mem::replace(&mut found[i], true) {
            continue;
        }
        match &description.types[i] {
            _ if description.private.contains(&i) => {}
            Is::Reference(memory) => next.push(description.memories[*memory].of),
            Is::String(list) | Is::Text(list) | Is::Vec(list) | Is::Slice(list) => {
                next.push(description.memories[list.memory].of);
            }
            Is::Struct(it) => next.extend(it.members.iter().map(|it| it.of)),
            Is::Enum(all) => {
                next.extend(all.iter().flat_map(|it| &it.members).map(|it| it.of));
            }
            _ => {}
        }
    }
    found
}

pub fn generate(description: &Description) -> Result<(String, Bindings), String> {
    let mut types = Vec::new();
    // The rest are of private fields, or of bytes that a caller lends as a region.
    let all = description.functions.iter().flat_map(|it| &it.parameters);
    let mut own: Vec<usize> = (all.filter(|it| it.lent.is_none()).map(|it| it.of)).collect();
    let taken = within(description, own.clone());
    own.extend(description.functions.iter().map(|it| it.result));
    let declared = within(description, own);
    for (i, ty) in description.types.iter().enumerate() {
        // A caller makes a borrow only to pass it on.
        let can_make =
            !description.opaque.contains(&i) && (taken[i] || !description.borrowed.contains(&i));
        types.push(match ty {
            _ if !declared[i] => Type::Undeclared,
            Is::Unit => Type::Unit,
            Is::Boolean => Type::Bool,
            Is::Single | Is::Double | Is::MaybeSingle | Is::MaybeDouble => Type::Number,
            Is::Integer(bits, signed) => Type::Integer(*bits, *signed),
            Is::Character => return Err("no web binding for char".into()),
            Is::Reference(memory) => Type::Reference(description.memories[*memory].of),
            Is::Hidden => Type::Hidden,
            _ if description.private.contains(&i) => Type::Hidden,
            Is::Struct(v) => Type::Struct(variant(v), can_make),
            Is::Enum(v) => Type::Enum(v.iter().map(variant).collect(), can_make),
            Is::String(list) | Is::Text(list) | Is::Vec(list) | Is::Slice(list) => {
                let memory = &description.memories[list.memory];
                Type::List {
                    element: memory.of,
                    text: matches!(ty, Is::String(_) | Is::Text(_)),
                    can_make: can_make && memory.new.is_some() && memory.store.is_some(),
                    can_split: memory.load.is_some(),
                }
            }
        });
    }
    let functions = description.functions.iter().map(|f| ts::Function {
        export: &f.export,
        call: &f.call,
        parameters: f
            .parameters
            .iter()
            .map(|p| {
                if p.lent.is_some() {
                    ts::Parameter::Region
                } else if let Is::Reference(memory) = description.types[p.of] {
                    ts::Parameter::Value(description.memories[memory].of)
                } else {
                    ts::Parameter::Value(p.of)
                }
            })
            .collect(),
        result: f.result,
    });
    let (text, bindings) = ts::generate(&description.names, &types, functions)?;
    let own = r#"export declare function instantiate(wasm: BufferSource, index: string): Promise<Api>;
/** Fixed-size reservations. Reacquire .bytes after memory growth and stop using a slot on release. */
export declare class RegionPool {
  constructor(api: Api, length: number, count?: number);
  acquire(): Region;
  release(slot: Region): void;
}
"#;
    Ok((format!("{text}{}{own}", ts::LOAD), bindings))
}
