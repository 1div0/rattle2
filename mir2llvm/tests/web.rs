//! Runs the web packages of `mir2llvm` in Node, Bun and headless Chromium, with the harness of `mir2wasmgc`.
//!
//! It needs the LLVM shell, so `cargo test` leaves it out: `just llvm-web`, or `just ci`.

#[allow(dead_code, reason = "`check.rs` uses the rest")]
mod kit;

#[path = "../../mir2wasmgc/tests/run/engines.rs"]
#[allow(dead_code, reason = "`mir2wasmgc` uses the rest")]
mod engines;

use engines::{Engine, at_once};
use kit::Crate;
use mir2llvm::web::{self, Built, Level, Source};
use serde_json::{Value, json};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn own() -> PathBuf {
    let own = std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets it");
    own.into()
}

/// The folder that has the harness, as `engines` asks for it.
fn here() -> PathBuf {
    own().join("../mir2wasmgc")
}

/// The folder of a crate whose MIR the gate knows that these tests read.
#[track_caller]
fn source(name: &str) -> PathBuf {
    let checks = fs::read_to_string(own().join("../quest.toml")).expect("a quest.toml");
    let mut parts = checks.split("\n[tests.");
    let part = parts.find(|it| it.starts_with("mir2llvm-web]"));
    let path = format!("\"rattle/{name}/mir/**\"");
    assert!(
        part.is_some_and(|it| it.contains(&path)),
        "[tests.mir2llvm-web] in quest.toml has no {path}"
    );
    own().join("../rattle").join(name)
}

fn build(source: &Source, level: Level, to: &Path) {
    let work = tempfile::tempdir().expect("a folder");
    let package = Built::new(source, "", level, work.path()).expect("a package");
    package.write(to).expect("its files");
}

/// What this part of `web.mjs` gives in each engine.
#[track_caller]
fn everywhere(engines: &[Engine], given: &Value) -> Vec<Value> {
    let script = &own().join("tests/web.mjs");
    let run = |engine: Engine| move || engine.main(script, &[given.to_string()]);
    at_once(engines.iter().copied().map(run).collect())
}

// ---- What Rattle's interpreter recorded

/// The last name of each of these paths.
fn ends(paths: &[String]) -> Vec<&str> {
    paths.iter().map(|it| kit::end(it)).collect()
}

/// Compares each recorded call and case of these exports with what both kinds of packages give, and looks for blocks that nobody freed.
#[track_caller]
fn agrees(name: &str, exports: Option<Vec<String>>) {
    let folder = source(name);
    let own = Crate::read(&folder).expect("its MIR");
    // The calls are of all exports.
    let has_calls = exports.is_none();
    let exports = exports.unwrap_or(own.exports.clone());
    let read = |file: &str| fs::read_to_string(folder.join("mir").join(file)).unwrap_or_default();
    let mut cases = own.recorded().expect("its cases");
    // The interpreter's own way to `comb`, whose exports `calls.txt` has.
    cases.retain(|it| exports.contains(it));
    let cases = ends(&cases);
    let is_ours = |it: &&str| cases.contains(&it.split(' ').next().unwrap_or_default());
    let rows = read("cases.txt");
    let rows = rows.lines().filter(is_ours).count();
    let calls = if has_calls {
        read("calls.txt")
    } else {
        String::new()
    };
    let drops = calls.lines().filter(|it| it.starts_with("{\"drop\":"));
    let drops = drops.count();
    let calls = calls.lines().count() - drops;
    assert!(rows + calls > 0, "{name} has no recording");
    // Those of a crate without `calls.txt` run within its cases.
    let uncalled: Vec<&str> = match calls {
        0 => ends(&exports)
            .into_iter()
            .filter(|it| !cases.contains(it))
            .collect(),
        _ => Vec::new(),
    };
    let wanted = json!({
        "calls": calls, "cases": rows, "drops": drops, "uncalled": uncalled.len(), "wrong": 0, "first": [], "left": 0,
    });
    let source = Source::read(&folder, exports).expect("its sources");
    let level = |level: Level, engines: &'static [Engine]| {
        let (source, folder, cases, wanted) = (&source, &folder, &cases, &wanted);
        move || {
            let out = tempfile::tempdir().expect("a folder");
            build(source, level, out.path());
            let given = json!({
                "run": "replay", "folder": out.path(), "crate": folder, "cases": cases, "hasCalls": has_calls,
                // Its recording has a `Window`, which no export makes.
                "makesOpaque": name == "comb",
            });
            for (engine, seen) in engines.iter().zip(everywhere(engines, &given)) {
                assert_eq!(&seen, wanted, "{name} in {engine:?} with {level:?}");
            }
        }
    };
    let fast: Box<dyn FnOnce() + Send> = Box::new(level(Level::Speed, &Engine::ALL));
    let small: Box<dyn FnOnce() + Send> = Box::new(level(Level::Size, &[Engine::Node]));
    at_once(vec![fast, small]);
}

#[test]
fn varint() {
    agrees("varint", None);
}

#[test]
fn comb() {
    agrees("comb", None);
}

#[test]
fn moq_auth() {
    agrees("moq_auth", None);
}

#[test]
fn moq_wire() {
    agrees("moq_wire", None);
}

#[test]
fn moq_route() {
    agrees("moq_route", None);
}

#[test]
fn moq_track() {
    agrees("moq_track", None);
}

#[test]
fn qmux() {
    agrees("qmux", None);
}

/// It has a `HashMap`, which `mir2wasmgc` refuses.
#[test]
fn a_hash_map() {
    let own = Crate::read(&source("moq_model")).expect("its MIR");
    let has = |name: &str| {
        let functions = own.package.program.functions.keys();
        functions.into_iter().any(|it| it.contains(name))
    };
    assert!(has("HashMap"));
    agrees("moq_model", None);
}

/// `zoo` calls through a `Box<dyn Shape>`, which `mir2wasmgc` refuses. The others have callbacks, SIMD and slices of slices.
#[test]
fn a_dyn() {
    let all = [
        "cases::zoo",
        "cases::vectors",
        "cases::count_cases",
        "cases::digit_cases",
        "cases::mask_cases",
        "cases::remaining_cases",
        "cases::reverse_cases",
        "crossing::crossing_cases",
        "parcels::parcels_cases",
    ];
    let exports = all.map(|it| format!("boundary::{it}")).to_vec();
    agrees("boundary", Some(exports));
}

// ---- What a program must not do at 32 bits

const TYPES: [&str; 12] = [
    "u8", "i8", "u16", "i16", "u32", "i32", "u64", "i64", "u128", "i128", "usize", "isize",
];

/// A crate with one function for each strict operator of each type, and each cast that has to fit.
fn operators() -> Source {
    let (mut mir, mut interface, mut exports) = (String::new(), String::new(), Vec::new());
    let mut add = |name: String, from: &[&str], to: &str, value: String| {
        let path = format!("ops::{name}");
        let parameters = from.iter().enumerate();
        let parameters = parameters.map(|(at, it)| format!("_{at}: {it}"));
        let parameters: Vec<String> = parameters.collect();
        let at = from.len();
        writeln!(
            mir,
            "fn {path}({}) -> {to} {{ let _{at}: {to} _{at} = {value} return _{at} }}",
            parameters.join(", ")
        )
        .expect("room");
        writeln!(interface, "public_fn {path} {{").expect("room");
        for (at, it) in from.iter().enumerate() {
            writeln!(interface, "parameter p{at} \"{it}\"").expect("room");
        }
        writeln!(interface, "result \"{to}\"\n}}").expect("room");
        exports.push(path);
    };
    for ty in TYPES {
        for op in ["add", "sub", "mul", "div", "rem"] {
            let value = format!("{op}.strict {ty} _0, _1");
            add(format!("{op}_{ty}"), &[ty, ty], ty, value);
        }
        for op in ["shl", "shr"] {
            let value = format!("{op}.strict {ty} _0, _1");
            add(format!("{op}_{ty}"), &[ty, "u32"], ty, value);
        }
        if ty.starts_with('i') {
            // MIR has no other way to say this.
            let value = format!("sub.strict {ty} 0:{ty}, _0");
            add(format!("neg_{ty}"), &[ty], ty, value);
        }
        for from in TYPES.into_iter().filter(|it| *it != ty) {
            let value = format!("cast {from} -> {ty} _0");
            add(format!("cast_{from}_{ty}"), &[from], ty, value);
        }
        if !ty.ends_with("128") {
            let value = format!("truncating_cast f64 -> {ty} _0");
            add(format!("whole_f64_{ty}"), &["f64"], ty, value);
        }
    }
    let package = rattle_fixtures::package("ops", &interface, &mir).expect("a package");
    Source::new(package, exports, &[]).expect("a source")
}

/// LLVM never gets to count on what Rattle proved for 64 bits: a number that doesn't fit in fewer traps, and so does each other mistake.
#[test]
fn what_overflows_traps() {
    let source = &operators();
    let level = |level: Level| {
        move || {
            let out = tempfile::tempdir().expect("a folder");
            build(source, level, out.path());
            let given = json!({ "run": "operators", "folder": out.path() });
            for seen in everywhere(&Engine::ALL, &given) {
                assert_eq!(seen["wrong"], json!([]), "{level:?}");
                assert_eq!(seen["functions"], json!(12 * 7 + 6 + 12 * 11 + 10));
                assert!(seen["trapped"].as_u64() > Some(1000), "{seen}");
                assert!(seen["gave"].as_u64() > Some(1000), "{seen}");
            }
            let given = json!({ "run": "trapped", "folder": out.path() });
            for seen in everywhere(&Engine::ALL, &given) {
                assert_eq!(seen, json!(true));
            }
        }
    };
    at_once(vec![level(Level::Speed), level(Level::Size)]);
}

// ---- The runtime

/// The allocator does what a list of its blocks says, and the functions for 128 bits what `BigInt` does.
#[test]
fn the_runtime() {
    let work = tempfile::tempdir().expect("a folder");
    let out = work.path().join("runtime.wasm");
    let object = web::runtime(work.path(), Level::Speed).expect("an object");
    let mut linker = web::linker(&[object], None);
    for it in [
        "mir2llvm_reallocate",
        "mir2llvm_allocate_zeroed",
        "mir2llvm_compare_bytes",
        "memcmp",
        "bcmp",
        "__multi3",
        "__muloti4",
        "__ashlti3",
        "__lshrti3",
        "__ashrti3",
    ] {
        linker.arg(format!("--export={it}"));
    }
    engines::succeeds(linker.arg("-o").arg(&out));
    let given = json!({ "run": "runtime", "module": out });
    for seen in everywhere(&Engine::ALL, &given) {
        assert_eq!(seen, json!(true));
    }
}

// ---- The binding

/// The harness of `mir2wasmgc` calls both bindings the same way, and `consumer.mts` has the types of both.
#[test]
fn the_binding() {
    let ours: [(&str, &[&str]); 5] = [
        ("moq_auth", &[""]),
        ("moq_wire", &["::join_paths"]),
        ("moq_mux_core", &["impl-Defaults::new", "annexb::rbsp"]),
        ("moq_msf", &["tracks::renditions_fit"]),
        ("slab", &["impl-StreamSlab::"]),
    ];
    let mut sources = Vec::new();
    for (name, parts) in ours {
        let folder = source(name);
        let mut exports = Crate::read(&folder).expect("its MIR").exports;
        exports.retain(|it| parts.iter().any(|part| it.contains(part)));
        assert!(!exports.is_empty(), "{name}");
        sources.push(Source::read(&folder, exports).expect("its sources"));
    }
    let source = Source::join(sources).expect("one program");
    let out = tempfile::tempdir().expect("a folder");
    build(&source, Level::Speed, out.path());
    let own = include_str!("../../mir2wasmgc/tests/consumer.mts");
    fs::write(out.path().join("consumer.mts"), own).expect("a file");
    fs::write(out.path().join("own.mts"), include_str!("web/consumer.mts")).expect("a file");
    engines::succeeds(
        Command::new("tsc")
            .args(["--strict", "--module", "nodenext", "--noEmitOnError"])
            .args(["--lib", "esnext,esnext.disposable,dom"])
            .args(["consumer.mts", "own.mts"])
            .current_dir(out.path()),
    );
    let given = json!({ "run": "binding", "folder": out.path() });
    for seen in everywhere(&Engine::ALL, &given) {
        assert_eq!(seen, json!(true));
    }
}

/// Nothing reads memory that its owner freed: not what borrows a region, nor what came out of a slice of another's values.
#[test]
fn a_borrow_ends_with_its_memory() {
    let interface = "public_fn t::same {
        lifetime \"a\"
        parameter it \"&'a [u8]\"
        result \"&'a [u8]\"
    }
    public_fn t::all {
        lifetime \"a\"
        parameter it \"&'a [Set]\" \"t::Set\"
        result \"&'a [Set]\" \"t::Set\"
    }
    public_type t::Set {
        derive \"Drop\"
        drop \"t::impl-Drop-for-Set::drop\"
        field \"bytes\" \"Vec<u8>\" public
    }";
    let mir = "fn t::same(_0: t1) -> t1 { term t0 = u8 term t1 = core::slice::RefSlice<t0> return _0 }
    fn t::all(_0: t1) -> t1 { term t0 = t::Set term t1 = core::slice::RefSlice<t0> return _0 }
    fn \"t::impl-Drop-for-Set::drop\"(_0: non_null) -> unit {
        term t0 = t::Set let _1: raw_pointer let _2: usize let _3: unit
        _1 = load *(_0: t0).0.0.0.0.0.0
        _2 = load *(_0: t0).0.0.0.0.0.1
        _3 = call \"heap::alloc::impl-Allocator-for-Heap::deallocate\"(_0, _1, _2, 1:usize)
        return _3
    }
    fn \"heap::alloc::impl-Allocator-for-Heap::deallocate\"(_0: non_null, _1: raw_pointer, _2: usize, _3: usize) -> unit { return 0:unit }
    type t::Set {
        term t0 = u8 term t1 = alloc::alloc::Global term t2 = impl \"alloc::alloc::impl-Allocator-for-Global\"
        term t3 = alloc::vec::Vec<t0, t1, t2> variant(t3)
    }
    type core::slice::RefSlice<t0> { variant(non_null, usize) }
    type alloc::vec::Vec<t0, t1, t2> { term t3 = alloc::vec::Header<t0> variant(t3, t1) }
    type alloc::vec::Header<t0> { variant(non_null, usize, usize) }
    type alloc::alloc::Global { variant() }";
    let package = rattle_fixtures::package("t", interface, mir).expect("a package");
    let exports = vec!["t::same".into(), "t::all".into()];
    let source = Source::new(package, exports, &[]).expect("a source");
    let out = tempfile::tempdir().expect("a folder");
    build(&source, Level::Speed, out.path());
    let given = json!({ "run": "borrows", "folder": out.path() });
    for seen in everywhere(&Engine::ALL, &given) {
        assert_eq!(seen, json!(true));
    }
}

/// Two objects of one call, a borrow that ended, and slices that overlap.
#[test]
fn aliases() {
    let mut journal = Crate::read(&source("boundary")).expect("its MIR").exports;
    journal.retain(|it| {
        it.contains("impl-Journal::")
            && ["new", "push", "append", "bytes", "finish"].contains(&kit::end(it))
    });
    let journal = Source::read(&source("boundary"), journal).expect("its sources");
    let mut motion = Crate::read(&source("h264_mc_spike"))
        .expect("its MIR")
        .exports;
    motion.retain(|it| kit::end(it) == "scalar_chroma");
    let motion = Source::read(&source("h264_mc_spike"), motion).expect("its sources");
    let out = tempfile::tempdir().expect("a folder");
    build(
        &Source::join(vec![journal, motion]).expect("one program"),
        Level::Speed,
        out.path(),
    );
    let given = json!({ "run": "shared", "folder": out.path(), "motion": source("h264_mc_spike") });
    for seen in everywhere(&Engine::ALL, &given) {
        assert_eq!(seen, json!(true));
    }
}

/// `index.json` only goes with the module that it was made with.
#[test]
fn the_contract() {
    let out = [(); 2].map(|()| tempfile::tempdir().expect("a folder"));
    for (name, out) in ["varint", "comb"].into_iter().zip(&out) {
        let folder = source(name);
        let exports = Crate::read(&folder).expect("its MIR").exports;
        let source = Source::read(&folder, exports).expect("its sources");
        build(&source, Level::Speed, out.path());
    }
    let given = json!({ "run": "shared", "folder": out[0].path(), "first": out[0].path(), "second": out[1].path() });
    for seen in everywhere(&Engine::ALL, &given) {
        assert_eq!(seen, json!(true));
    }
}
