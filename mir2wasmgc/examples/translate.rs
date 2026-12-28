//! With `package`, OUT is a directory with the optimized web binding for the selected exports.
//! Writes a crate's module: `translate CRATE_FOLDER OUT [opt] [names] [described] [with=MIR] [only=PATH]...`. `described`
//! also writes `OUT.json`, and functions for a test to make each value. `with` adds a file of MIR that calls the crate's, whose lines
//! that start with `//` are comments, and `only` then names functions of any of it.

use mir2wasmgc::{Options, Source, describe, generate, translate};
use rattle_ir::{parse, proof};
use std::path::Path;

#[path = "../src/instead.rs"]
mod instead;

fn main() -> Result<(), String> {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let [folder, out, flags @ ..] = &all[..] else {
        return Err("it takes a crate's folder and a file".into());
    };
    for flag in flags {
        if !matches!(flag.as_str(), "opt" | "names" | "described" | "package")
            && !flag.starts_with("only=")
            && !flag.starts_with("with=")
        {
            return Err(format!("unknown translate option: {flag}"));
        }
    }
    let has = |name: &str| flags.iter().any(|it| it == name);
    let mut source = Source::read_web(Path::new(folder), !has("package"))?;
    let only: Vec<String> = flags
        .iter()
        .filter_map(|it| it.strip_prefix("only="))
        .map(str::to_string)
        .collect();
    let more = flags.iter().find_map(|it| it.strip_prefix("with="));
    let options = Options {
        is_optimized: has("opt"),
        has_names: has("names"),
    };
    let write = |name: &str, bytes: Vec<u8>| {
        std::fs::write(name, bytes).map_err(|error| format!("can't write {name}: {error}"))
    };
    if let Some(more) = more {
        let mut program = source.package.program;
        let text = proof::read(Path::new(more))?;
        let lines: Vec<&str> = text.lines().filter(|it| !it.starts_with("//")).collect();
        program.join(parse::parse(&lines.join("\n"))?)?;
        instead::put(&mut program)?;
        let paths: Vec<&str> = only.iter().map(|it| &**it).collect();
        return write(out, translate(&program, &paths, options)?);
    }
    if !only.is_empty() {
        source.exports = only;
    }
    if has("package") {
        return mir2wasmgc::web(vec![source])?.write(Path::new(out));
    }
    if has("described") {
        let (module, json) = describe(&source, options)?;
        write(&format!("{out}.json"), json.into_bytes())?;
        return write(out, module);
    }
    write(out, generate(&source, options)?)
}
