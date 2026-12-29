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

/// The API of `slab`, which has records, handles and borrows.
fn slab() -> Api {
    let folder = std::path::Path::new("../rattle/slab");
    crate::read(folder, crate::Caller::C).unwrap().api
}

/// The contracts of C and of Node.
fn contracts(api: &Api) -> [u64; 2] {
    let abi = Abi::new(api, "slab").unwrap();
    [contract_hash(&abi), native_contract_hash(&abi)]
}

#[test]
fn documentation_is_no_part_of_the_contract() {
    let mut api = slab();
    let before = contracts(&api);
    api.objects[0].docs += " More.";
    api.objects[0].methods[0].docs += " More.";
    api.functions[0].docs += " More.";
    assert_eq!(contracts(&api), before);
}

#[test]
fn whatever_changes_the_abi_changes_the_contract() {
    let before = contracts(&slab());
    let changes: [fn(&mut Api); 4] = [
        |api| {
            api.objects[0].methods.pop();
        },
        |api| api.objects[0].sync = !api.objects[0].sync,
        |api| api.functions[0].ok = Type::Bool,
        |api| api.functions[0].path.last_mut().unwrap().push('x'),
    ];
    for (n, change) in changes.into_iter().enumerate() {
        let mut api = slab();
        change(&mut api);
        let after = contracts(&api);
        assert!(after[0] != before[0] && after[1] != before[1], "change {n}");
    }
}

#[test]
fn the_header_refers_to_the_witness_of_its_contract() {
    let api = slab();
    let made = header(&Abi::new(&api, "slab").unwrap());
    let witness = format!("slab_abi_{:016x}", made.contract);
    assert!(made.text.contains(&format!("void {witness}(void);")));
    assert!(made.text.contains(&format!("= &{witness};")));
}
