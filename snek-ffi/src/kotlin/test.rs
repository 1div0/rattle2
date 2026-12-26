use super::*;
#[test]
fn no_fast_loop() {
    let api = crate::read(
        std::path::Path::new("../rattle/slab"),
        crate::Caller::Kotlin,
    )
    .unwrap()
    .api;
    let f = api
        .functions
        .iter()
        .find(|f| f.name() == "cache_cases")
        .unwrap();
    assert!(!leaf(f, None));
}
