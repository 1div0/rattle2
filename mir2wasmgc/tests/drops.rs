//! Compare destructor elision with the same programs keeping every drop.

mod run;

use mir2wasmgc::{Options, Source, generate};
use run::OPTIMIZED;
use std::fmt::Write;
use std::fs;

/// `swapped` drops two owned strings. In `owners`, dropping Arc clones makes
/// the last owner unique again, which changes the recorded result.
#[test]
fn drop_elision_preserves_recorded_results() {
    let folder = run::source("collections");
    let mut source = Source::read(&folder).expect("collections MIR");
    let exports = ["owners", "swapped"];
    source.exports = exports
        .map(|name| format!("collections::shared::{name}"))
        .into();

    let kept = generate(
        &source,
        Options {
            is_optimized: false,
            ..OPTIMIZED
        },
    )
    .expect("all drops");
    let elided = generate(&source, OPTIMIZED).expect("optimized module");
    assert!(kept != elided, "the programs must exercise drop elision");

    let directory = tempfile::tempdir().expect("a folder");
    let files = ["kept.wasm", "elided.wasm"].map(|it| directory.path().join(it));
    fs::write(&files[0], kept).expect("all drops");
    fs::write(&files[1], elided).expect("optimized module");

    let mut rows = String::new();
    for line in fs::read_to_string(folder.join("mir/calls.txt"))
        .expect("recordings")
        .lines()
    {
        let it: serde_json::Value = serde_json::from_str(line).expect("recorded call");
        if let Some(name) = it["call"].as_str().filter(|name| exports.contains(name)) {
            writeln!(rows, "{name} u32:{} u32:{}", it["args"][0], it["result"]).expect("a row");
        }
    }
    let answers = directory.path().join("answers.txt");
    fs::write(&answers, rows).expect("interpreter answers");
    run::compare(&files, &answers, &exports);
}
