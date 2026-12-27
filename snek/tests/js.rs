//! Check the actual CLI, including the output a build script sees on refusal.
#![cfg(feature = "wasmgc")]

use serde_json::{Value, json};
use std::process::Command;

#[test]
fn mixed_memory_is_reported_before_any_files_are_written() {
    let folder = tempfile::tempdir().unwrap();
    let out = folder.path().join("package");
    let output = Command::new(env!("CARGO_BIN_EXE_snek"))
        .args(["js", "moq_json", "--copy-report", "--fail-on-copy", "--out"])
        .arg(&out)
        .current_dir("..")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("host-to-GC copy"), "{error}");
    let report: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        report.contains(&json!({
            "export": "moq_json::read", "parameter": 0, "ty": "&[u8]", "copy_back": false
        })),
        "{report:?}"
    );
    assert!(!out.exists());
}

#[test]
fn interpreter_exports_are_opt_in() {
    for include in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_snek"));
        cmd.args(["js", "slab", "--copy-report"]);
        if include {
            cmd.arg("--include-tests");
        } else {
            cmd.arg("--fail-on-copy");
        }
        let output = cmd
            .arg("--out")
            .arg(folder.path())
            .current_dir("..")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
        assert!(report.is_empty(), "{report:?}");
        let index: Value =
            serde_json::from_slice(&std::fs::read(folder.path().join("index.json")).unwrap())
                .unwrap();
        let exported = |path: &str| {
            index["functions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["export"] == path)
        };
        assert!(exported("slab::store::impl-StreamSlab::append"));
        assert_eq!(exported("slab::cases::cache_cases"), include);
    }
}
