//! Runs what the web backend writes, in each engine.
#![allow(dead_code, reason = "no test uses all of it")]

pub mod engines;
pub mod oracle;

pub use engines::Engine;
use engines::at_once;
use mir2llvm::Options;
use serde_json::json;
use std::path::{Path, PathBuf};

/// The options used by `snek js`.
pub const OPTIMIZED: Options = Options {
    target: mir2llvm::Target::Wasm32,
    ..Options::default()
};

/// The folder that this file's crate is in.
pub fn here() -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .expect("Cargo sets it")
        .into()
}

pub fn write(folder: &Path, files: &[(String, String)]) {
    for (name, text) in files {
        std::fs::write(folder.join(name), text).expect("a file");
    }
}

/// The folder of a crate whose MIR the gate knows that these tests read, so it runs them again once that changes.
#[track_caller]
pub fn source(name: &str) -> PathBuf {
    let checks = std::fs::read_to_string(here().join("../quest.toml")).expect("a quest.toml");
    let mut parts = checks.split("\n[tests.");
    let own = parts.find(|it| it.starts_with("mir2llvm-web]"));
    let path = format!("\"rattle/{name}/mir/**\"");
    assert!(
        own.is_some_and(|it| it.contains(&path)),
        "[tests.mir2llvm-web] in quest.toml has no {path}"
    );
    here().join("../rattle").join(name)
}

/// Only local runs can opt out of Bun and Chromium.
pub fn engines() -> &'static [Engine] {
    match std::env::var_os("MIR2LLVM_WEB_FAST") {
        None => &Engine::ALL,
        Some(it) if it == "1" => &[Engine::Node],
        Some(it) => panic!("MIR2LLVM_WEB_FAST can only be `1`, not {it:?}"),
    }
}

/// What a script's `main` gives for this in each engine, all at once.
#[track_caller]
pub fn everywhere(script: &str, given: &str) -> Vec<serde_json::Value> {
    let script = &here().join("tests").join(script);
    let run = |engine: Engine| move || engine.main(script, &[given.to_string()]);
    at_once(engines().iter().copied().map(run).collect())
}

/// Check every export against the same scalar answers in each engine.
#[track_caller]
pub fn compare(modules: &[PathBuf], answers: &Path, exports: &[&str]) {
    let given = json!({ "modules": modules, "answers": answers }).to_string();
    for (engine, seen) in engines().iter().zip(everywhere("compare.mjs", &given)) {
        let seen = seen.as_array().expect("one for each module");
        assert_eq!(seen.len(), modules.len());
        for (file, seen) in modules.iter().zip(seen) {
            assert_eq!(seen["wrong"], 0, "{file:?} in {engine:?}: {seen:#}");
            for it in exports {
                assert!(!seen["called"][it].is_null(), "nothing calls {it}");
            }
        }
    }
}
