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

#[test]
fn opaque_values_have_native_content_equality_and_hashes() {
    for (folder, equals, hashes) in [("../rattle/moq_track", 5, 5), ("../rattle/slab", 3, 3)] {
        let library = crate::read(std::path::Path::new(folder), crate::Caller::Kotlin).unwrap();
        let files = super::files(&library).unwrap();
        let bindings = files
            .iter()
            .find_map(|(path, text)| (path == "kotlin/Bindings.kt").then_some(text))
            .unwrap();
        assert_eq!(bindings.matches("override fun equals").count(), equals);
        assert_eq!(bindings.matches("override fun hashCode").count(), hashes);
        assert!(!bindings.contains("bytes.contentEquals"));
    }
}
