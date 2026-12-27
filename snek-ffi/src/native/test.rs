use super::react::{Names, own, replaced};

#[test]
fn a_package_of_react_native_has_its_own_names() {
    let names = Names::new("moq_wire").unwrap();
    assert_eq!(
        own(
            "cpp/LIBRARY_jsi.h MODULEModule PACKAGE dev.snek.PLAIN",
            &names
        ),
        "cpp/moq_wire_jsi.h SnekMoqWireModule moq_wire dev.snek.moqwire"
    );
    for name in ["", "9p", "_a", "a-b", "a.b", "é"] {
        assert!(Names::new(name).is_err(), "{name}");
    }
}

/// The JavaScript that both packages have differs in two lines, and it is found if those are others by now.
#[test]
fn a_line_that_is_gone_is_an_error() {
    assert_eq!(replaced("a b", ["b", "c"]).as_deref(), Ok("a c"));
    assert!(replaced("a", ["b", "c"]).is_err());
    assert!(replaced("b b", ["b", "c"]).is_err());
}
