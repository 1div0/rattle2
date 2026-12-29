//! Offline publication checks with platform commands replaced by deterministic stubs.

use flate2::{Compression, write::GzEncoder};
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use tar::Builder;
use tempfile::TempDir;

fn executable(path: &Path, body: &str) {
    fs::write(path, body).expect("write stub");
    let mut permissions = fs::metadata(path).expect("stub metadata").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions).expect("make stub executable");
}

fn git_binary() -> String {
    std::env::var_os("PATH")
        .expect("PATH")
        .to_string_lossy()
        .split(':')
        .map(Path::new)
        .map(|path| path.join("git"))
        .find(|path| path.is_file())
        .expect("git on PATH")
        .display()
        .to_string()
}

#[test]
fn web_publish_dry_run_uses_offline_cli_stubs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let artifacts = TempDir::new().expect("artifacts");
    let source_commit = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .expect("git");
    let source_commit = String::from_utf8(source_commit.stdout)
        .expect("git utf8")
        .trim()
        .to_owned();
    let archive = artifacts.path().join("snek_moq-web-0.0.0.tgz");
    let attestation = format!(
        "{{\"name\":\"snek_moq\",\"version\":\"0.0.0\",\"source_commit\":\"{source_commit}\",\"mir\":{{}},\"files\":{{}}}}"
    );
    let gzip = GzEncoder::new(
        File::create(&archive).expect("archive"),
        Compression::best(),
    );
    let mut tar = Builder::new(gzip);
    let mut header = tar::Header::new_gnu();
    header.set_mode(0o644);
    header.set_mtime(0);
    header.set_size(attestation.len() as u64);
    tar.append_data(&mut header, "package/snek-ffi.json", attestation.as_bytes())
        .expect("attestation entry");
    tar.into_inner()
        .expect("tar finish")
        .finish()
        .expect("gzip finish");

    let rattle_commit = fs::read_to_string(root.join("snek.toml"))
        .expect("snek.toml")
        .lines()
        .find_map(|line| {
            line.strip_prefix("commit = \"")
                .and_then(|it| it.strip_suffix('"'))
        })
        .expect("rattle commit")
        .to_owned();
    let metadata = serde_json::json!({
        "schema": 1,
        "name": "snek_moq",
        "cargo_name": "snek-moq",
        "version": "0.0.0",
        "source_commit": source_commit,
        "rattle_commit": rattle_commit,
        "mir": {},
        "artifacts": ["snek_moq-web-0.0.0.tgz"]
    });
    fs::write(
        artifacts.path().join("metadata.json"),
        serde_json::to_vec(&metadata).expect("metadata json"),
    )
    .expect("metadata");

    let stubs = TempDir::new().expect("stubs");
    let real_git = git_binary();
    executable(
        &stubs.path().join("git"),
        &format!(
            "#!/bin/sh\nif [ \"$1\" = ls-remote ] && [ \"$3\" = origin ]; then exit 0; fi\nexec {real_git} \"$@\"\n"
        ),
    );
    executable(
        &stubs.path().join("npm"),
        "#!/bin/sh\ncase \"$1\" in view) printf '[]\\n';; *) exit 0;; esac\n",
    );
    let old_path = std::env::var("PATH").expect("PATH");
    let output = Command::new(env!("CARGO_BIN_EXE_snek"))
        .args([
            "ffi",
            "publish",
            "ffi",
            "--version",
            "0.0.0",
            "--lang",
            "web",
            "--artifacts",
            artifacts.path().to_str().expect("artifact path"),
            "--dry-run",
        ])
        .current_dir(root)
        .env("PATH", format!("{}:{old_path}", stubs.path().display()))
        .output()
        .expect("run publish");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("dry run"));
}
