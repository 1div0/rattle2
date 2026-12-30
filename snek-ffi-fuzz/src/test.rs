use super::*;
use crate::check::Failure;
use crate::model::{Arg, Callee, Case, Op, Refused};
use crate::run::Stage;
use std::collections::BTreeSet;

fn cases() -> impl Iterator<Item = Case> {
    (0..300).map(|seed| generate::case(seed, SIZE))
}

fn refused(case: &Case) -> impl Iterator<Item = &Refused> {
    case.script.iter().flat_map(|it| match it {
        Op::Call { then, .. } | Op::Drop { then, .. } => then.as_slice(),
        Op::Refused(it) => std::slice::from_ref(it),
    })
}

#[test]
fn a_seed_is_one_case_that_a_program_can_do() {
    for (seed, case) in cases().enumerate() {
        assert!(case.is_valid(), "seed {seed}");
        assert!(
            case == generate::case(seed as u64, SIZE),
            "seed {seed} made two"
        );
    }
}

/// Each kind of function and of mistake that the generator knows is there soon, so that none is dead.
#[test]
fn every_shape_is_made() {
    let mut words = BTreeSet::new();
    for case in cases().take(60) {
        for it in case.callees() {
            words.insert(match it.owner() {
                Some(_) => it.method(),
                None => it
                    .method()
                    .trim_end_matches(|it: char| it.is_ascii_digit())
                    .into(),
            });
        }
        words.extend(refused(&case).map(|it| it.misuse.word().into()));
    }
    let all = "add append borrowed f find finish fork freed items len moved new next null out outlived push reader rest sum tag";
    let found: Vec<&str> = words.iter().map(String::as_str).collect();
    assert_eq!(found.join(" "), all);
}

#[test]
fn every_smaller_case_is_one_that_a_program_can_do() {
    for case in cases().take(20) {
        let less = shrink::smaller(&case);
        assert!(!less.is_empty());
        for it in less {
            assert!(it.is_valid());
            // It writes each of them without a panic, too.
            assert!(it.files().iter().all(|it| !it.1.is_empty()));
        }
    }
}

/// A shrinker that kept a case for its size alone would never end.
#[test]
fn it_finds_the_one_call_that_matters() {
    let fails = |case: &Case| {
        let mut all = case.script.iter().flat_map(Op::calls);
        all.any(|it| matches!(it.callee, Callee::Push(_)))
    };
    let failure = |stage| Failure {
        kind: check::Kind {
            language: None,
            stage,
            words: String::new(),
        },
        why: "a push".into(),
    };
    let case = cases().find(fails).unwrap();
    let (case, _) = shrink::shrink(&case, failure(Stage::Run), &|it, _| match fails(it) {
        true => Err(failure(Stage::Run)),
        // Another failure is none of ours.
        false => Err(failure(Stage::Compile)),
    });
    // A push needs a handle, which only one call makes.
    assert!(case.script.len() <= 2, "{:?}", case.script);
    let given = case
        .script
        .iter()
        .flat_map(Op::calls)
        .flat_map(|it| &it.args);
    assert!(given.filter(|it| matches!(it, Arg::Object(_))).count() <= 1);
}

#[test]
fn it_says_what_is_wrong_with_its_arguments() {
    let given = |words: &str| arguments(&words.split(' ').map(str::to_owned).collect::<Vec<_>>());
    let all = given("--start 7 --minutes 0.5 --lang web,c,web").unwrap();
    assert!(all.start == 7 && all.seeds.is_none() && all.time == Some(Duration::from_secs(30)));
    assert!(all.languages == Some(vec![Language::C, Language::Web]));
    for it in [
        "--lang rust",
        "--lang",
        "--seeds 0",
        "--seeds x",
        "--minutes -1",
        "--language c",
    ] {
        assert!(given(it).is_err(), "{it}");
    }
}

/// Puts a bug into the bindings of one language, as their generator could have it, and has the fuzzer find it and make the case small.
/// `run.sh --test` has what these need.
fn finds(name: &str, language: Language, tamper: bind::Tamper) {
    let root = std::fs::canonicalize("..").unwrap();
    let folder = root.join(format!(".tmp/fuzz/control-{name}"));
    let _ = std::fs::remove_dir_all(&folder);
    let mut setup = Setup::new(
        root,
        folder.clone(),
        vec![Language::C, Language::Web],
        Some(tamper),
    )
    .unwrap();
    // A seed may have nothing that the bug is about, but not each of some.
    let found = (0..5).find_map(|seed| {
        let case = generate::case(seed, SIZE);
        Some((setup.check(&case, None).err()?, case))
    });
    let (failure, case) = found.expect("nobody saw the bug");
    let is_it = |it: &Failure| (it.kind.language, it.kind.stage) == (Some(language), Stage::Run);
    assert!(is_it(&failure), "{failure}");
    let (small, failure) = shrink::shrink(&case, failure, &|it, kind| setup.check(it, Some(kind)));
    assert!(is_it(&failure), "{failure}");
    assert!(
        small.script.len() <= 3,
        "{} steps are left: {:?}",
        small.script.len(),
        small.script
    );
    // Without the bug it is a case like any other.
    setup.tamper = None;
    if let Err(it) = setup.check(&small, None) {
        panic!("{it}");
    }
    std::fs::remove_dir_all(folder).unwrap();
}

/// Two variants of each enum have each other's number, as C sees them.
#[test]
#[ignore = "it needs what `run.sh --test` has"]
fn finds_a_marshal_bug() {
    finds("marshal", Language::C, |path, text| {
        if path == "include/fuzzed.h" {
            *text = text
                .replace("_K0 = 0", "_K0 = 1")
                .replace("_K1 = 1", "_K1 = 0");
        }
    });
}

/// JavaScript still has a handle after its value moved.
#[test]
#[ignore = "it needs what `run.sh --test` has"]
fn finds_a_mistake_that_nobody_refuses() {
    finds("moved", Language::Web, |path, text| {
        if path == "web/index.mjs" {
            let right = "removeHandle(token);\n\t\t\t\t\tmoved.push(item);";
            assert!(text.contains(right), "the runtime changed");
            *text = text.replace(right, "item.loan = null;\n\t\t\t\t\tmoved.push(item);");
        }
    });
}
