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
