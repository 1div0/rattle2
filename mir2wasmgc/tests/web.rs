//! The optimized packages, including the binding and its refusal paths.
mod run;

use mir2wasmgc::Source;
use run::{Engine, everywhere, source};
use serde_json::json;
use std::fs;
use std::process::Command;

fn package(sources: Vec<Source>, out: &std::path::Path) -> Result<(), String> {
    mir2wasmgc::web(sources)?.write(out)
}

const WEB: [&str; 9] = [
    "moq_wire",
    "moq_auth",
    "moq_route",
    "moq_mux_core",
    "slab",
    "moq_track",
    "qmux",
    "moq_json",
    "moq_msf",
];

fn compile_consumer(folder: &std::path::Path) {
    assert_eq!(
        fs::read(folder.join("index.d.ts")).unwrap(),
        fs::read(folder.join("index.d.mts")).unwrap()
    );
    fs::write(folder.join("consumer.mts"), include_str!("consumer.mts")).unwrap();
    let status = Command::new("tsc")
        .args([
            "--strict",
            "--module",
            "nodenext",
            "--lib",
            "esnext,esnext.disposable,dom",
            "--noEmitOnError",
            "consumer.mts",
        ])
        .current_dir(folder)
        .status()
        .unwrap();
    assert!(status.success(), "generated declarations do not type-check");
}

fn check(names: &[&str]) {
    let folder = tempfile::tempdir().unwrap();
    let mut crates = Vec::new();
    let mut wanted = json!({});
    let mut sources = Vec::new();
    for &name in names {
        let path = source(name);
        let own = Source::read(&path).unwrap();
        let manifest: toml::Table = fs::read_to_string(path.join("snek.toml"))
            .unwrap()
            .parse()
            .unwrap();
        let interpreted: Vec<String> = manifest["rs"]["interpreted"].clone().try_into().unwrap();
        let cases: Vec<_> = interpreted
            .iter()
            .map(|it| it.rsplit("::").next().unwrap())
            .collect();
        let scripts = fs::read_to_string(path.join("mir/cases.txt")).unwrap();
        // These two have whole scripts only. Each script calls the crate internally.
        let (calls, uncalled) = match name {
            "moq_json" | "moq_msf" => {
                assert!(
                    !path.join("mir/calls.txt").exists(),
                    "also check the new single calls"
                );
                (String::new(), own.exports.len() - cases.len())
            }
            _ => (fs::read_to_string(path.join("mir/calls.txt")).unwrap(), 0),
        };
        let drops = calls
            .lines()
            .filter(|line| line.starts_with("{\"drop\":"))
            .count();
        if matches!(name, "moq_route" | "moq_track") {
            // `replay` compares every calls.txt answer, so this is a stepwise
            // trace check rather than a single final hash.
            let steps = calls.lines().filter(|line| !line.starts_with("{\"drop\":"));
            assert!(
                steps.count() > 0,
                "{name} must record state after each script step"
            );
        }
        wanted[name] = json!({"calls": calls.lines().count() - drops, "drops": drops, "cases": scripts.lines().count(),
            "uncalled": uncalled, "wrong": 0, "first": []});
        let exports = if name == "slab" {
            own.public_exports()
        } else {
            own.exports.clone()
        };
        crates.push(json!({"name":name,"path":path,"cases":cases,"exports":exports}));
        sources.push(own);
    }
    package(sources, folder.path()).unwrap();
    if names.len() > 1 {
        compile_consumer(folder.path());
        let description: serde_json::Value =
            serde_json::from_slice(&fs::read(folder.path().join("index.json")).unwrap()).unwrap();
        let memories = description["memories"].as_array().unwrap();
        let mut found = false;
        for memory in memories {
            let element = &description["types"][memory["of"].as_u64().unwrap() as usize];
            let bulk = memory["pointer"] == 2 && element == &json!({"integer": [8, false]});
            found |= bulk;
            for name in ["load_bytes", "store_bytes"] {
                assert_eq!(
                    memory[name].is_string(),
                    bulk,
                    "{name} for {element}: {memory}"
                );
            }
        }
        assert!(found, "missing GC byte array");
    }
    let given = json!({"folder":folder.path(),"crates":crates});
    for (engine, seen) in Engine::ALL
        .into_iter()
        .zip(everywhere("web.mjs", &given.to_string()))
    {
        assert_eq!(seen, wanted, "{names:?} in {engine:?}");
    }
}

#[test]
fn production_ingress_stays_in_linear_memory() {
    let mut sources = Vec::new();
    for name in ["qmux", "moq_wire"] {
        let own = Source::read_web(&source(name), false).unwrap();
        assert!(
            !own.exports
                .iter()
                .any(|it| it.contains("::cases::") || it.ends_with("_cases"))
        );
        sources.push(own);
    }
    let module = mir2wasmgc::web(sources).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let ingress = [
        ("qmux::edge::impl-Endpoint::handle_record", 1),
        ("moq_wire::messages::read", 2),
    ];
    for (path, _) in ingress {
        assert!(
            !module.copies.iter().any(|it| it.export == path),
            "{:?}",
            module.copies
        );
    }
    module.write(folder.path()).unwrap();
    // Check the actual slice type as well as the report. Even a copied argument
    // has a linear 'lent' memory for the host side of the shell.
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(folder.path().join("index.json")).unwrap()).unwrap();
    for (path, parameter) in ingress {
        let function = index["functions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["export"] == path)
            .unwrap();
        let arg = &function["parameters"][parameter];
        let of = arg["of"].as_u64().unwrap() as usize;
        let memory = &index["types"][of]["slice"]["memory"];
        assert_eq!(memory, &arg["lent"], "{path}");
        assert_eq!(
            index["memories"][memory.as_u64().unwrap() as usize]["linear"],
            1,
            "{path}"
        );
    }
}

#[test]
fn joined() {
    check(&WEB);
}

#[test]
fn separate() {
    for name in WEB {
        check(&[name]);
    }
}

#[test]
fn slab_metadata_keeps_store_facade_names() {
    let folder = tempfile::tempdir().unwrap();
    package(vec![Source::read(&source("slab")).unwrap()], folder.path()).unwrap();
    let description: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(folder.path().join("index.json")).unwrap())
            .unwrap();
    let names = description["names"].as_array().unwrap();
    assert!(names.iter().any(|name| name == "slab::store::StreamSlab"));
    assert!(
        !names
            .iter()
            .any(|name| name.as_str().unwrap().starts_with("slab_store::store::"))
    );
}

#[test]
fn kuic_base_metadata_keeps_varint_facade_names() {
    let mut source = Source::read(&source("kuic_base")).unwrap();
    source.exports.retain(|path| {
        matches!(
            path.rsplit("::").next(),
            Some("varint_size" | "read_varint" | "write_varint")
        )
    });
    let (_, json) = mir2wasmgc::describe(&source, Default::default()).unwrap();
    let description: serde_json::Value = serde_json::from_str(&json).unwrap();
    let names = description["names"].as_array().unwrap();
    for expected in [
        "kuic_base::coding::UnexpectedEnd",
        "kuic_base::varint::VarIntBoundsExceeded",
    ] {
        assert!(
            names.iter().any(|name| name == expected),
            "missing {expected}"
        );
    }
    assert!(!names.iter().any(|name| {
        name.as_str().unwrap().starts_with("kuic_varint::coding::")
            || name.as_str().unwrap().starts_with("kuic_varint::varint::")
    }));
}

#[test]
fn refuses_shared_mutable_reference() {
    let path = source("boundary");
    let mut counter = Source::read(&path).unwrap();
    counter
        .exports
        .retain(|path| path.ends_with("Counter::new") || path.ends_with("Counter::add"));
    let folder = tempfile::tempdir().unwrap();
    let error = package(vec![counter], folder.path()).unwrap_err();
    assert!(
        error.contains("shared reference") && error.contains("can change"),
        "{error}"
    );
}

#[test]
fn aliases() {
    let folder = tempfile::tempdir().unwrap();
    let mut journal = Source::read(&source("boundary")).unwrap();
    journal.exports.retain(|path| {
        path.contains("impl-Journal::")
            && matches!(
                path.rsplit("::").next(),
                Some("new" | "push" | "append" | "bytes" | "finish")
            )
    });
    let mut motion = Source::read(&source("h264_mc_spike")).unwrap();
    motion
        .exports
        .retain(|path| path.ends_with("::scalar_chroma"));
    package(vec![journal, motion], folder.path()).unwrap();
    let given = json!({"folder":folder.path(), "motion":source("h264_mc_spike")});
    for seen in everywhere("web.mjs", &given.to_string()) {
        assert_eq!(seen, true);
    }
}

#[test]
fn abi_contract_rejects_stale_metadata_and_swapped_modules() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    package(
        vec![Source::read(&source("moq_wire")).unwrap()],
        first.path(),
    )
    .unwrap();
    package(
        vec![Source::read(&source("moq_auth")).unwrap()],
        second.path(),
    )
    .unwrap();
    let given = json!({"first":first.path(),"second":second.path()});
    for seen in everywhere("web.mjs", &given.to_string()) {
        assert_eq!(seen, true);
    }
}

#[test]
fn lent_element_stride_checks_and_counts() {
    let folder = tempfile::tempdir().unwrap();
    let mut wire = Source::read(&source("wire_simd")).unwrap();
    wire.exports.retain(|path| {
        path.ends_with("wire_simd::scalar_read_varints")
            || path.ends_with("wire_simd::impl-Read::count")
            || path.ends_with("wire_simd::impl-Read::used")
    });
    package(vec![wire], folder.path()).unwrap();
    let given = json!({"lent":folder.path(),"crate":source("wire_simd")});
    for seen in everywhere("web.mjs", &given.to_string()) {
        assert_eq!(seen, true);
    }
}

#[test]
fn lent_stride_widths() {
    // The binding over a module that the test writes, with what it imports.
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in [
        ("index.mjs", include_str!("../web.mjs")),
        ("shared.mjs", snek_ts::SHARED),
    ] {
        std::fs::write(folder.path().join(name), text).unwrap();
    }
    let given = json!({"widths":folder.path()});
    for seen in everywhere("web.mjs", &given.to_string()) {
        assert_eq!(seen, true);
    }
}

#[test]
fn scalar_float_nan_round_trips_in_javascript() {
    let mut interface = String::new();
    let mut mir = String::new();
    let mut exports = Vec::new();
    for (name, surface, ty) in [
        ("single", "f32", "f32"),
        ("double", "f64", "f64"),
        ("maybe_single", "MaybeNan<f32>", "maybe_nan_f32"),
        ("maybe_double", "MaybeNan<f64>", "maybe_nan_f64"),
    ] {
        let path = format!("nan::{name}");
        interface.push_str(&format!(
            "public_fn {path} {{\nparameter value \"{surface}\"\nresult \"{surface}\"\n}}\n"
        ));
        mir.push_str(&format!("fn {path}(_0: {ty}) -> {ty} {{ return _0 }}\n"));
        exports.push(path);
    }
    let source = Source {
        name: "nan".into(),
        package: rattle_fixtures::package("nan", &interface, &mir).unwrap(),
        exports,
    };
    let folder = tempfile::tempdir().unwrap();
    package(vec![source], folder.path()).unwrap();
    let given = json!({"folder":folder.path(), "nan": true});
    for seen in everywhere("web.mjs", &given.to_string()) {
        assert_eq!(seen, true);
    }
}
