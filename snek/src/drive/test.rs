use super::*;

#[test]
fn a_hosted_build_compares_one_input_of_each_kind() {
    let inputs = |names: &[&str]| -> Outputs {
        let each = names
            .iter()
            .map(|it| ((*it).to_owned(), Digest::of(it.as_bytes())));
        each.collect()
    };
    let both = inputs(&["a.hosted.json", "a.joined.json", "a.proven.json"]);
    for (extension, name) in [
        (HOSTED_JOINED, "a.joined.json"),
        (HOSTED_PROVEN, "a.proven.json"),
    ] {
        let found = only(&both, extension).unwrap();
        assert_eq!(found, Some(&Digest::of(name.as_bytes())));
        assert_eq!(only(&inputs(&["a.hosted.json"]), extension).unwrap(), None);
        let twice = [name.to_owned(), format!("b{extension}")];
        let twice = inputs(&twice.each_ref().map(String::as_str));
        let error = only(&twice, extension).unwrap_err().to_string();
        assert!(
            error.contains("more than one") && error.ends_with(extension),
            "{error}"
        );
    }
}
