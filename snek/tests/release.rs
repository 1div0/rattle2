//! `snek release` as `snek` has it. The tests of `snek-release` are of all that it plans.
#![cfg(feature = "release")]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use tempfile::TempDir;

fn run(command: &mut Command) -> Output {
    let output = command.output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert_ne!(output.status.code(), Some(2), "{said}");
    output
}

#[test]
fn plans_a_repository_with_nothing_of_rattle() {
    let folder = TempDir::new().unwrap();
    let write = |path: &str, text: &str| {
        let path = folder.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write("repo/snek.toml", "[release.policy]\ndefault = \"fix\"\n");
    write(
        "repo/Cargo.toml",
        "[package]\nname = \"fresh\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    write("repo/src/lib.rs", "pub fn f() {}\n");
    write("index/config.json", "{\"dl\": \"file:///nowhere\"}");
    let repo = folder.path().join("repo");
    let tool = |program: &str| {
        let mut command = Command::new(program);
        command
            .current_dir(&repo)
            .env_remove("CARGO_MANIFEST_DIR")
            .env("XDG_CACHE_HOME", folder.path().join("cache"));
        command
    };
    assert!(run(tool("git").args(["init", "-q"])).status.success());
    let cargo = ["generate-lockfile", "--offline", "--quiet"];
    assert!(run(tool(env!("CARGO")).args(cargo)).status.success());

    let plan = |words: &[&str]| {
        let mut command = tool(env!("CARGO_BIN_EXE_snek"));
        command.args(["release", "plan", "--json", "--index"]);
        run(command.arg(Path::new("../index")).args(words))
    };
    // Its first release adds an API, which is more than a fix.
    let over = plan(&[]);
    assert_eq!(over.status.code(), Some(1));
    let said = String::from_utf8_lossy(&over.stderr);
    assert!(
        said.contains("above its fix ceiling: first release"),
        "{said}"
    );
    let allowed = plan(&["--no-check", "--max", "additive"]);
    assert_eq!(allowed.status.code(), Some(0));
    assert_eq!(allowed.stdout, over.stdout);
    let planned: serde_json::Value = serde_json::from_slice(&allowed.stdout).unwrap();
    assert_eq!(planned["crates"][0]["next"], "0.1.0");
}
