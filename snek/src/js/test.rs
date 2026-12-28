use super::library_sources;
use rattle_lower::library::Library;
use std::path::Path;

/// The web's package of `ffi/library.toml` has what that picks of each crate, and not all that the crate's own `snek.toml` exports.
#[test]
fn a_library_exports_what_it_picks() -> Result<(), Box<dyn std::error::Error>> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ffi");
    let sources = library_sources(Library::read(&folder)?);
    let names: Vec<_> = sources.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["moq_wire", "slab", "moq_auth", "moq_mux_core"]);
    assert_eq!(
        sources[0].exports,
        ["moq_wire::messages::read", "moq_wire::messages::write"]
    );
    let slab = &sources[1].exports;
    assert!(slab.contains(&"slab::cache::impl-Cache::new".to_owned()));
    assert!(slab.iter().all(|it| it.starts_with("slab::cache::")));
    Ok(())
}
