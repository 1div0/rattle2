use super::library_exports;
use rattle_lower::library::Library;
use std::collections::BTreeSet;
use std::path::Path;

/// The web's package of `ffi/library.toml` has what that picks of each crate, and not all that the crate's own `snek.toml` exports.
#[test]
fn a_library_exports_what_it_picks() -> Result<(), Box<dyn std::error::Error>> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ffi");
    let exports = library_exports(&Library::read(&folder)?);
    let of = |name: &str| -> Vec<&str> {
        let all = exports.iter().map(String::as_str);
        all.filter(|it| it.split("::").next() == Some(name))
            .collect()
    };
    let crates: BTreeSet<_> = exports
        .iter()
        .filter_map(|it| it.split("::").next())
        .collect();
    assert_eq!(
        crates,
        ["moq_auth", "moq_mux_core", "moq_wire", "slab"].into()
    );
    assert_eq!(
        of("moq_wire"),
        ["moq_wire::messages::read", "moq_wire::messages::write"]
    );
    let slab = of("slab");
    assert!(slab.contains(&"slab::cache::impl-Cache::new"));
    assert!(slab.iter().all(|it| it.starts_with("slab::cache::")));
    Ok(())
}
