use super::*;

#[test]
fn no_fast_loop() {
    let api = crate::read(
        std::path::Path::new("../rattle/slab"),
        crate::Caller::Kotlin,
    )
    .unwrap()
    .api;
    let (owner, f) = api.all().find(|(_, f)| f.name() == "first").unwrap();
    assert!(leaf(f, owner.as_ref()));
    let mut looping = f.clone();
    // The transitive MIR effect of adding a loop, keeping the same plain signature.
    looping.no_block = false;
    assert!(!leaf(&looping, owner.as_ref()));
    let loop_in_mir = api
        .functions
        .iter()
        .find(|f| f.name() == "cache_cases")
        .unwrap();
    assert!(!loop_in_mir.no_block);
    assert!(!leaf(loop_in_mir, None));
}
