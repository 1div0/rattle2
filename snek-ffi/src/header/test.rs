use super::*;
use crate::ir::Api;

#[test]
fn nodiscard_with_msvc_language_version() {
    let api = Api::default();
    let text = header(&Abi::new(&api, "test").unwrap()).text;
    let (guard, _) = text
        .split_once("\n#define TEST_MUST_USE [[nodiscard]]")
        .unwrap();
    let guard = guard.lines().last().unwrap();
    assert!(
        guard.contains("|| (defined(_MSVC_LANG) && _MSVC_LANG >= 201703L)"),
        "{guard}"
    );
}
