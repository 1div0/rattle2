use super::RUNTIME;
use crate::emit::WASM32_DECLARATIONS;

/// The runtime defines just what a module's text says that it can call. `wasm-ld` compares the types.
#[test]
fn the_runtime_has_what_a_module_declares() {
    let declared = WASM32_DECLARATIONS.lines().filter_map(|it| {
        let (_, name) = it.split_once('@')?;
        Some(name.split_once('(')?.0)
    });
    let mut count = 0;
    for name in declared {
        count += 1;
        let is_defined = |it: &str| {
            it.contains(&format!("{name}(")) && it.ends_with('{') && !it.starts_with('\t')
        };
        assert!(RUNTIME.lines().any(is_defined), "wasm32.c has no {name}");
    }
    assert_eq!(count, 7);
}
