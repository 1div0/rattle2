//! Links a module, and writes the files that a program loads. LLVM's `opt`, `llc` and `wasm-ld`, `clang` for the runtime and Binaryen's
//! `wasm-opt` are the pinned ones. Only tests check what each does.

use super::{Description, RUNTIME, Source, translate, typescript};
use crate::tools::{self, run_within, save};
use crate::{Options, Target, wide};
use rattle_ir::types::Result;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// The version of `index.json`'s own shape.
const SCHEMA: u32 = 1;
/// The custom section of `index.wasm` that says which `index.json` it goes with.
const CONTRACT: &str = "snek.contract";
const INDEX: &str = "snek.index";
/// As much as `rustc` gives a program for wasm32. It comes first in the memory, so a stack that is too deep traps at the address 0.
const STACK: u32 = 1 << 20;
/// The largest crate of ours takes `opt` half a minute on a host with other work.
const LIMIT: Duration = Duration::from_secs(600);
/// The only release that the tests ran.
const BINARYEN: &str = "wasm-opt version 133";

/// What every engine has that `web.mjs` runs in, and `clang` has on for wasm32 by itself.
const FEATURES: [&str; 7] = [
    "--enable-bulk-memory",
    "--enable-bulk-memory-opt",
    "--enable-multivalue",
    "--enable-mutable-globals",
    "--enable-nontrapping-float-to-int",
    "--enable-reference-types",
    "--enable-sign-ext",
];

/// What the optimizers are for: both `-O3`, or Binaryen's `-Oz` and LLVM's, which is `-O2` with each function marked `minsize`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Speed,
    Size,
}

/// The files of a package, by what is in them.
#[derive(Debug)]
pub struct Package {
    pub wasm: Vec<u8>,
    pub index: String,
    pub declarations: String,
}

#[derive(Serialize)]
struct Index<'d> {
    #[serde(flatten)]
    description: &'d Description,
    schema: u32,
    contract: &'d str,
    bindings: snek_ts::Bindings,
}

impl Package {
    /// Translates and links a program. It works in this folder, and leaves there what each tool wrote.
    pub fn new(source: &Source, features: &str, level: Level, work: &Path) -> Result<Package> {
        let options = Options {
            target: Target::Wasm32,
            features: features.into(),
            is_small: level == Level::Size,
            ..Options::default()
        };
        let web = translate(source, &options)?;
        let (declarations, bindings) = typescript::generate(&web.description)?;
        let json = serde_json::to_vec(&web.description).map_err(|it| it.to_string())?;
        let digest = Sha256::digest(json);
        let contract: String = digest[..8].iter().map(|it| format!("{it:02x}")).collect();
        let index = Index {
            description: &web.description,
            schema: SCHEMA,
            contract: &contract,
            bindings,
        };
        let index = serde_json::to_string(&index).map_err(|it| it.to_string())?;

        let mut objects = vec![object(work, "module", &web.module.text, level)?];
        objects.push(runtime(work, level)?);
        let mut helpers = None;
        if web.module.needs_wide {
            helpers = Some(object(work, "wide", &wide(&options)?.text, level)?);
        }
        let linked = work.join("linked.wasm");
        run_within(
            linker(&objects, helpers.as_deref()).arg("-o").arg(&linked),
            LIMIT,
        )?;
        let wasm = work.join("index.wasm");
        run_within(&mut optimizer(&linked, features, level, &wasm)?, LIMIT)?;
        let mut wasm = std::fs::read(&wasm).map_err(|it| format!("{}: {it}", wasm.display()))?;
        add_section(&mut wasm, CONTRACT, contract.as_bytes());
        add_section(&mut wasm, INDEX, index.as_bytes());
        Ok(Package {
            wasm,
            index,
            declarations,
        })
    }

    /// Writes the files that a program loads by `index.mjs`.
    pub fn write(&self, to: &Path) -> Result<()> {
        let failed = |it: std::io::Error| format!("{}: {it}", to.display());
        std::fs::create_dir_all(to).map_err(failed)?;
        let files: [(&str, &[u8]); 6] = [
            ("index.wasm", &self.wasm),
            ("index.json", self.index.as_bytes()),
            ("index.d.ts", self.declarations.as_bytes()),
            ("index.d.mts", self.declarations.as_bytes()),
            ("index.mjs", include_bytes!("../../web.mjs")),
            ("shared.mjs", snek_ts::SHARED.as_bytes()),
        ];
        for (name, bytes) in files {
            std::fs::write(to.join(name), bytes).map_err(failed)?;
        }
        Ok(())
    }
}

/// An object of a module's text.
fn object(work: &Path, name: &str, text: &str, level: Level) -> Result<PathBuf> {
    let from = save(work.join(name).with_extension("ll"), text)?;
    let (bitcode, object) = (from.with_extension("bc"), from.with_extension("o"));
    let passes = match level {
        Level::Speed => "default<O3>",
        // LLVM 23 has no `Oz` of its own any more, and takes the `minsize` of each function instead.
        Level::Size => "default<O2>",
    };
    run_within(&mut tools::passes(passes, &from, &bitcode), LIMIT)?;
    let mut llc = Command::new("llc");
    llc.args(["-O3", "-filetype=obj"]).arg(&bitcode);
    run_within(llc.arg("-o").arg(&object), LIMIT)?;
    Ok(object)
}

/// The object of `wasm32.c`.
pub fn runtime(work: &Path, level: Level) -> Result<PathBuf> {
    let source = save(work.join("wasm32.c"), RUNTIME)?;
    let object = source.with_extension("o");
    let mut clang = tools::plain_clang(Target::Wasm32);
    // Or `clang` makes a call of `memcmp` of the loop that is `memcmp`.
    clang.args(["-std=c23", "-fno-builtin", "-Wall", "-Wextra", "-Werror"]);
    clang.arg(match level {
        Level::Speed => "-O2",
        Level::Size => "-Oz",
    });
    run_within(clang.arg("-c").arg(&source).arg("-o").arg(&object), LIMIT)?;
    Ok(object)
}

/// `wasm-ld`, which refuses each function that nothing defines. The helpers are only linked if something calls one.
pub fn linker(objects: &[PathBuf], helpers: Option<&Path>) -> Command {
    let mut linker = Command::new("wasm-ld");
    linker
        .args([
            "--no-entry",
            "--gc-sections",
            "--stack-first",
            "--strip-all",
        ])
        .args(["-z", &format!("stack-size={STACK}")])
        .args(objects);
    if let Some(it) = helpers {
        linker.arg("--start-lib").arg(it).arg("--end-lib");
    }
    linker
}

fn optimizer(from: &Path, features: &str, level: Level, to: &Path) -> Result<Command> {
    let version = run_within(Command::new("wasm-opt").arg("--version"), LIMIT)?;
    if !wasm_opt_version_is_supported(&version) {
        return Err(format!(
            "a web package needs {BINARYEN}, and not {}",
            version.trim()
        ));
    }
    let mut optimizer = Command::new("wasm-opt");
    optimizer.args(FEATURES);
    if features.split(',').any(|it| it == "+simd128") {
        optimizer.arg("--enable-simd");
    }
    optimizer.arg(match level {
        Level::Speed => "-O3",
        Level::Size => "-Oz",
    });
    optimizer.arg(from).arg("-o").arg(to);
    Ok(optimizer)
}

fn wasm_opt_version_is_supported(output: &str) -> bool {
    // The official Windows build includes the release tag after the version.
    matches!(
        output.trim(),
        "wasm-opt version 133" | "wasm-opt version 133 (version_133)"
    )
}

/// Adds a custom section to the end of a module.
fn add_section(module: &mut Vec<u8>, name: &str, bytes: &[u8]) {
    let sized = |bytes: &[u8]| {
        let mut all = leb128(bytes.len());
        all.extend_from_slice(bytes);
        all
    };
    let content = [&sized(name.as_bytes())[..], bytes].concat();
    module.push(0);
    module.extend(sized(&content));
}

fn leb128(mut number: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    while number > 0x7f {
        bytes.push((number & 0x7f) as u8 | 0x80);
        number >>= 7;
    }
    bytes.push(number as u8);
    bytes
}

#[cfg(test)]
mod test {
    use super::wasm_opt_version_is_supported;

    #[test]
    fn accepts_supported_binaryen_versions() {
        assert!(wasm_opt_version_is_supported("wasm-opt version 133\n"));
        assert!(wasm_opt_version_is_supported("wasm-opt version 133\r\n"));
        assert!(wasm_opt_version_is_supported(
            "wasm-opt version 133 (version_133)\r\n"
        ));
        assert!(!wasm_opt_version_is_supported(
            "wasm-opt version 133 (version_132)\r\n"
        ));
        assert!(!wasm_opt_version_is_supported("wasm-opt version 132\n"));
    }
}
