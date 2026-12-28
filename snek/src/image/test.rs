use super::*;

#[test]
fn proof_inputs_are_staged_below_private_foreign_directory() {
    assert_eq!(
        place("runner", "proofs/imports.o").unwrap(),
        std::path::PathBuf::from("tests/image/.tmp/proofs/runner.foreign/imports.o")
    );
    assert_eq!(
        place("runner", "crates/a/src/lib.rt").unwrap(),
        std::path::PathBuf::from("tests/image/crates/a/src/lib.rt")
    );
    assert_eq!(
        place("runner", "proofs/a/inputs.o").unwrap(),
        std::path::PathBuf::from("tests/image/proofs/a/inputs.o")
    );
    assert!(place("runner", "/proofs/imports.o").is_err());
}

#[test]
fn manifest_selection_follows_the_image_script() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("tests/image");
    let selected = root.join("native/image/Cargo.toml");
    let deeper = root.join("native/bench/image/Cargo.toml");
    std::fs::create_dir_all(selected.parent().unwrap()).unwrap();
    std::fs::create_dir_all(deeper.parent().unwrap()).unwrap();
    std::fs::write(&selected, "[package]\n").unwrap();
    std::fs::write(&deeper, "[package]\n").unwrap();
    let script = folder.path().join("image.sh");
    std::fs::write(
        &script,
        "cargo fetch --manifest-path tests/image/native/image/Cargo.toml\n",
    )
    .unwrap();
    assert_eq!(find_manifest(&root, &script).unwrap(), Some(selected));
    // A vendored workspace that the script doesn't build is no reason to run Cargo.
    std::fs::write(&script, "exec cc -o \"$1\" tests/image/a.c\n").unwrap();
    assert_eq!(find_manifest(&root, &script).unwrap(), None);
}
#[test]
fn only_the_mbx_shim_leaves_the_path() -> Result<()> {
    let root = tempfile::tempdir()?;
    let folder = |name: &str| root.path().join(name);
    let (moved, checkout) = (folder("moved"), folder("mbx-checkout/bin"));
    for it in [&moved, &checkout] {
        std::fs::create_dir_all(it)?;
    }
    std::fs::write(moved.join("mbx-target"), "/bin/mbx\n")?;
    let path = std::env::join_paths([&folder("share/mbx/bin"), &checkout, &moved, &folder("bin")])?;
    let kept = std::env::join_paths([&checkout, &folder("bin")])?;
    assert_eq!(without_mbx(&path)?, kept);
    assert_eq!(without_mbx(&kept)?, kept);
    Ok(())
}

// `link` reads our own PATH, so this runs again in a process with the shim
// first. That process also writes the scripts it runs, as a fork of another
// test could hold them open here (ETXTBSY).
#[cfg(unix)]
#[test]
fn link_skips_the_mbx_shim_and_leaves_no_work_directory() -> Result<()> {
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};
    const ROOT: &str = "SNEK_TEST_IMAGE_LINK";
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
        let root = tempfile::tempdir()?;
        let own = std::env::var_os("PATH").context("there is no PATH")?;
        let fakes = ["share/mbx/bin", "toolchain"].map(|it| root.path().join(it));
        let path = std::env::join_paths(fakes.into_iter().chain(std::env::split_paths(&own)))?;
        let name = "image::test::link_skips_the_mbx_shim_and_leaves_no_work_directory";
        let status = Command::new(std::env::current_exe()?)
            .args(["--exact", name])
            .env(ROOT, root.path())
            .env("PATH", path)
            .status()?;
        ensure!(status.success(), "linking with the shim failed: {status}");
        return Ok(());
    };
    for (folder, script) in [
        (
            "share/mbx/bin",
            "mkdir -p \"$HOME/.cache/mbx\"\necho shim >&2\nexit 1",
        ),
        ("toolchain", "echo \"$1\" >>tmp/calls"),
    ] {
        fs::create_dir_all(root.join(folder))?;
        let cargo = root.join(folder).join("cargo");
        fs::write(&cargo, format!("#!/bin/sh\n{script}\n"))?;
        fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755))?;
    }
    let script = root.join("image.sh");
    fs::write(
        &script,
        "set -eu\ncargo build --manifest-path tests/image/native/image/Cargo.toml\n[ \"$CARGO_HOME\" = \"$PWD/tmp/cargo\" ]\necho image >\"$1\"\n",
    )?;
    let manifest = root.join("Cargo.toml");
    fs::write(
        &manifest,
        "[package]\nname = \"image\"\nversion = \"0.0.0\"\n",
    )?;

    let sealed = crate::sandbox::test::sealed(&root)?;
    let work = sealed.stage(
        vec![("image.sh", script), ("native/image/Cargo.toml", manifest)],
        Some("native_ffi"),
        false,
    )?;
    let mut text = String::new();
    let code = link(&work, "native_ffi", "tests/image/image.sh", &mut text)?;
    assert_eq!(code, 0, "{text}");
    assert_eq!(
        fs::read_to_string(work.path("tmp/calls"))?,
        "fetch\nbuild\n"
    );
    assert!(!work.path("home/.cache").exists());
    let folder = work.path("");
    drop(work);
    assert!(!folder.exists());
    Ok(())
}
