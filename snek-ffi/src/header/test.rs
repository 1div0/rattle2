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

/// A crate's own name is refused if the header declares it for the runtime or for a borrow, as C would have it twice.
#[test]
fn names_that_the_header_has() {
    let folder = std::path::Path::new("../rattle/lent");
    let library = crate::read(folder, crate::Caller::C).expect("a library");
    for name in [
        "hold",
        "hold_ptr",
        "Bytes_ref_is_some",
        "Bytes_ref_len",
        "Bytes_ref_hold",
        "Bytes_mut_hold",
        "Vec_Mark_ref_len",
        "Tally_ref_is_some",
        "Tally_callback_check",
    ] {
        let mut api = library.api.clone();
        let marked = api.functions.iter().find(|it| it.name() == "marked");
        let mut own = marked.expect("marked").clone();
        *own.path.last_mut().expect("a name") = name.into();
        api.functions.push(own);
        let error = Abi::new(&api, "lent").err().expect(name);
        assert!(
            error.ends_with(&format!("would both be `lent_{name}` in C")),
            "{error}"
        );
    }
}
