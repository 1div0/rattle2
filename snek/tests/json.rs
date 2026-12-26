//! Check stdout and exit codes together. Parsing the entire stream detects stray progress output.
use serde_json::{Value, json};
use std::process::Command;

fn invoke(args: &[&str], code: i32) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_snek"))
        .args(args)
        .arg("--json")
        .current_dir("..")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(code), "{args:?}: {out:?}");
    let value: Value =
        serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"));
    assert_eq!(value["ok"], code == 0);
    assert!(value["diagnostics"].is_array());
    value
}

#[test]
fn preflight_errors_are_one_document_on_stdout() {
    for (name, args) in [
        ("check", &["check", "slab", "--only", "a,"][..]),
        ("status", &["status", "moq_aut"]),
        ("cache verify", &["cache", "verify", "--bad-option"]),
        (
            "inspect wide",
            &["inspect", "wide", "slab", "does_not_exist"],
        ),
        #[cfg(feature = "rs")]
        ("rs emit", &["rs", "emit", "does_not_exist"]),
        #[cfg(feature = "llvm")]
        ("c", &["c", "slab"]),
        #[cfg(feature = "ffi")]
        ("ffi", &["ffi", "slab"]),
        #[cfg(feature = "wasmgc")]
        ("js", &["js", "does_not_exist"]),
        #[cfg(all(unix, feature = "rs"))]
        ("test", &["test", "--target", "no_such_target"]),
    ] {
        let value = invoke(args, 2);
        assert_eq!(value["command"], name, "{value}");
        assert!(!value["error"].as_str().unwrap().is_empty());
        if name == "status" {
            assert!(value["error"].as_str().unwrap().contains("moq_auth"));
        }
    }
}

#[test]
fn wide_reports_each_crate() {
    let value = invoke(&["inspect", "wide", "slab"], 0);
    assert_eq!(value["command"], "inspect wide");
    assert_eq!(value["crates"], json!(["slab"]));
    let entry = &value["entries"][0];
    assert_eq!(entry["crate"], "slab");
    assert!(entry["all"].as_u64().unwrap() > 0);
    assert!(entry["library"].is_u64());
    assert!(entry["wide"].is_array());
}

#[cfg(any(feature = "rs", feature = "ffi", feature = "wasmgc"))]
#[test]
fn backends_list_the_files_they_wrote() {
    for (name, args) in [
        #[cfg(feature = "rs")]
        ("rs emit", &["rs", "emit", "slab"][..]),
        #[cfg(feature = "ffi")]
        ("ffi", &["ffi", "slab", "--lang", "c,cpp"][..]),
        #[cfg(feature = "wasmgc")]
        ("js", &["js", "slab"][..]),
    ] {
        let out = tempfile::tempdir().unwrap();
        let mut args = args.to_vec();
        args.extend(["--out", out.path().to_str().unwrap()]);
        let value = invoke(&args, 0);
        assert_eq!(value["command"], name);
        assert_eq!(value["crates"], json!(["slab"]));
        let paths = value["artifacts"].as_array().unwrap();
        assert!(!paths.is_empty());
        for file in paths {
            let path = std::path::Path::new(file.as_str().unwrap());
            assert!(path.starts_with(out.path()) && path.is_file(), "{file}");
        }
    }
}
