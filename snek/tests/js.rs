//! Check the actual CLI, including the output a build script sees on refusal.
#![cfg(feature = "llvm")]

use serde_json::Value;
use std::process::Command;

#[test]
fn interpreter_exports_are_opt_in() {
    for include in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_snek"));
        cmd.args(["js", "slab"]);
        if include {
            cmd.arg("--include-tests");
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
