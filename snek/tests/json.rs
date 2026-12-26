//! Pre-flight failures stay machine-readable for commands that already support `--json`.

use serde_json::Value;
use std::process::Command;

#[test]
fn a_manifest_error_is_one_json_document_on_stdout() {
    let output = Command::new(env!("CARGO_BIN_EXE_snek"))
        .args(["status", "moq_aut", "--json"])
        .current_dir("..")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["command"], "status");
    assert!(value["error"].as_str().unwrap().contains("moq_auth"));
}

#[test]
fn a_clap_error_is_one_json_document_on_stdout() {
    let output = Command::new(env!("CARGO_BIN_EXE_snek"))
        .args(["check", "--json", "--only", ""])
        .current_dir("..")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["command"], "check");
    assert!(
        value["error"]
            .as_str()
            .unwrap()
            .contains("value is required")
    );
}
