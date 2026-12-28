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
}
