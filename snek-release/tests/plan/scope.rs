//! What `--changed` and `--package` cover, and where the configuration may be.

use super::*;

/// A library `alpha`, a library `beta` on it, and a library `solo`, published with an archive that no longer documents.
fn beside_a_broken_crate() -> Fixture {
    let fixture = Fixture::seeded("beside a broken crate", || {
        let fixture = Fixture::build(
            "",
            &[
                ("alpha", "0.1.0", ""),
                ("beta", "0.1.0", ON_ALPHA),
                ("solo", "0.1.0", ""),
            ],
        );
        fixture.edit(
            "solo/src/lib.rs",
            "compile_error!(\"no toolchain builds this\");\n",
        );
        fixture.commit("chore: break solo", "");
        fixture.publish();
        fixture.edit("solo/src/lib.rs", "pub fn f() {}\n");
        fixture.commit("fix(solo): build", "");
        fixture
    });
    fixture.check_api();
    fixture
}

fn names(plan: &Value) -> Vec<&str> {
    let crates = plan["crates"].as_array().unwrap();
    crates.iter().map(|c| c["name"].as_str().unwrap()).collect()
}

/// The crates that `--changed REV` plans.
fn changed(fixture: &Fixture, rev: &str) -> Vec<String> {
    let plan =
        plan_with(fixture, &["--changed", rev]).unwrap_or_else(|e| panic!("plan failed: {e}"));
    names(&plan).into_iter().map(str::to_string).collect()
}

/// The crates whose published API some plan of the fixture documented.
fn documented(fixture: &Fixture) -> Vec<String> {
    let Ok(cache) = std::fs::read_dir(fixture.cache().join("snek/release/rustdoc")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = cache
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .filter(|name| !name.ends_with(".artifacts.json"))
        .map(|name| name.split_once("-0.").unwrap().0.to_string())
        .collect();
    names.sort();
    names
}

#[test]
fn a_scoped_plan_reads_no_unrelated_crate() {
    let fixture = beside_a_broken_crate();
    fixture.edit("alpha/src/lib.rs", "pub fn renamed() {}\n");
    fixture.commit("fix(alpha): rename f", "");
    // Neither may a scoped plan look the crate up.
    assert!(
        fixture
            .run()
            .unwrap_err()
            .contains("no toolchain builds this")
    );
    std::fs::remove_dir_all(fixture.cache()).unwrap();
    write(
        &fixture.index.join(index_path("solo")),
        "not an index line\n",
    );
    assert!(fixture.run().unwrap_err().contains("looking up solo"));

    for args in [["--changed", "HEAD~1"], ["--package", "alpha"]] {
        let plan = plan_with(&fixture, &args).unwrap();
        expect(
            &plan,
            &[("alpha", "0.2.0", "minor"), ("beta", "0.1.1", "patch")],
        );
        assert_eq!(lints(&plan, "alpha"), ["function_missing"]);
        let units = plan["units"].as_array().unwrap();
        assert!(units.iter().all(|u| {
            u["crates"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["name"] != "solo")
        }));
    }
    assert_eq!(documented(&fixture), ["alpha", "beta"]);
    // The gate is on the crates in scope.
    let err = plan_with(&fixture, &["--changed", "HEAD~1", "--max", "additive"]).unwrap_err();
    assert!(err.contains("alpha 0.1.0 -> 0.2.0 is breaking"), "{err}");
}

#[test]
fn a_dependency_of_a_changed_crate_counts_as_released() {
    let fixture = chain();
    fixture.check_api();
    fixture.edit("alpha/src/lib.rs", "pub fn renamed() {}\n");
    fixture.commit("fix(alpha): rename f", "");
    fixture.edit("beta/src/lib.rs", "pub fn f() { let _ = 1; }\n");
    fixture.commit("fix(beta): f", "");
    let plan = plan_with(&fixture, &["--changed", "HEAD~1"]).unwrap();
    // It depends on alpha, which has a break of its own that this change is not about.
    expect(&plan, &[("beta", "0.1.1", "patch")]);
    assert_eq!(plan["blocked"], json!([]));
    assert_eq!(documented(&fixture), ["beta"]);
}

#[test]
fn a_change_to_no_crate_plans_nothing_and_passes() {
    let fixture = beside_a_broken_crate();
    fixture.edit("docs/guide.md", "guide\n");
    fixture.commit("docs: guide", "");
    for rev in ["HEAD", "HEAD~1"] {
        let plan = plan_with(&fixture, &["--changed", rev, "--max", "fix"]).unwrap();
        assert_eq!(plan, json!({"crates": [], "units": [], "blocked": []}));
    }
    assert_eq!(documented(&fixture), [""; 0]);
    let err = plan_with(&fixture, &["--changed", "nope"]).unwrap_err();
    assert!(err.contains("nope names no commit"), "{err}");
}

#[test]
fn changed_compares_the_working_tree_with_the_merge_base() {
    let fixture = pair();
    fixture.git(&["checkout", "-q", "-b", "topic"]);
    assert_eq!(changed(&fixture, "main"), [""; 0]);
    fixture.edit("beta/src/new.rs", "pub fn new() {}\n");
    assert_eq!(changed(&fixture, "main"), ["beta"], "an untracked file");
    fixture.commit("fix(beta): new", "");
    // What the base has since then is no change of this branch.
    fixture.git(&["checkout", "-q", "main"]);
    fixture.edit("alpha/src/lib.rs", "pub fn f() { let _ = 1; }\n");
    fixture.commit("fix(alpha): f", "");
    fixture.git(&["checkout", "-q", "topic"]);
    assert_eq!(changed(&fixture, "main"), ["beta"]);
    // A file that moves from one crate to another changes both.
    fixture.git(&["mv", "beta/README.md", "alpha/MOVED.md"]);
    fixture.commit("docs: move", "");
    assert_eq!(changed(&fixture, "HEAD~1"), ["alpha", "beta"]);
}

#[test]
fn what_every_crate_inherits_changes_every_crate() {
    let fixture = pair();
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "snek.toml",
        "rust-toolchain.toml",
        ".cargo/config.toml",
        ".gitignore",
    ] {
        let at = fixture.root.join(path);
        let text = std::fs::read_to_string(&at).unwrap_or_default();
        fixture.edit(path, &format!("{text}# Touched.\n"));
        assert_eq!(changed(&fixture, "HEAD"), ["alpha", "beta"], "{path}");
        fixture.git(&["stash", "-q", "--include-untracked"]);
    }
    // Such a file below only one crate is only its own.
    fixture.edit("alpha/.gitignore", "scratch\n");
    assert_eq!(changed(&fixture, "HEAD"), ["alpha"]);
}

#[cfg(unix)]
#[test]
fn a_linked_file_is_of_each_crate_that_links_it() {
    let fixture = pair();
    fixture.edit("shared/table.rs", "pub const N: u8 = 1;\n");
    std::os::unix::fs::symlink(
        "../../shared/table.rs",
        fixture.root.join("beta/src/table.rs"),
    )
    .unwrap();
    fixture.commit("fix(beta): share a table", "");
    assert_eq!(changed(&fixture, "HEAD"), [""; 0]);
    fixture.edit("shared/table.rs", "pub const N: u8 = 2;\n");
    assert_eq!(changed(&fixture, "HEAD"), ["beta"]);
}

#[test]
fn package_takes_who_shares_a_version_line() {
    let fixture = Fixture::new(
        "[workspace.package]\nversion = \"0.1.0\"\n[release]\ngroups = { pair = [\"left\", \"right\"] }\n",
        &[
            ("left", "0.1.0", ""),
            ("lower", "0.1.0", "publish = false\n"),
            ("right", "0.1.0", ""),
            ("solo", "0.1.0", ""),
            (
                "upper",
                "0.1.0",
                "[dependencies]\nright = { path = \"../right\", version = \"0.1.0\" }\n",
            ),
        ],
    );
    for name in ["alone", "both"] {
        let manifest = format!(
            "[package]\nname = \"{name}\"\nversion.workspace = true\nedition = \"2024\"\nlicense = \"MIT\"\ndescription = \"fixture\"\n"
        );
        fixture.edit(&format!("{name}/Cargo.toml"), &manifest);
        fixture.edit(&format!("{name}/src/lib.rs"), "pub fn f() {}\n");
    }
    let root = std::fs::read_to_string(fixture.root.join("Cargo.toml")).unwrap();
    fixture.edit(
        "Cargo.toml",
        &root.replace("members = [", "members = [\"alone\", \"both\", "),
    );
    fixture.lock();
    fixture.commit("feat: inheritors", "");
    fixture.publish();

    let planned = |args: &[&str]| {
        let plan = plan_with(&fixture, args).unwrap();
        names(&plan).join(" ")
    };
    assert_eq!(planned(&["--package", "left"]), "left right upper");
    assert_eq!(planned(&["--package", "alone"]), "alone both");
    assert_eq!(planned(&["--package", "upper,solo"]), "solo upper");
    assert_eq!(
        planned(&["--package", "upper", "--package", "solo"]),
        "solo upper"
    );
    assert_eq!(
        planned(&["--package", "lower"]),
        "",
        "no release is of an unpublished crate"
    );
    let err = plan_with(&fixture, &["--package", "nope"]).unwrap_err();
    assert!(
        err.contains("--package names nope, which is not a workspace member"),
        "{err}"
    );
    let err = plan_with(&fixture, &["--package", "left", "--changed", "HEAD"]).unwrap_err();
    assert!(err.contains("cannot be used with"), "{err}");
}

/// A candidate's own crates count, and not only those that differ in the working tree.
#[test]
fn changed_compares_the_trial_merge_of_a_candidate() {
    let fixture = pair();
    fixture.check_api();
    fixture.git(&["branch", "next"]);
    fixture.edit("alpha/src/lib.rs", "pub fn f() { let _ = 1; }\n");
    fixture.commit("fix(alpha): f", "");
    fixture.git(&["checkout", "-q", "next"]);
    fixture.edit("beta/src/lib.rs", "pub fn renamed() {}\n");
    fixture.commit("fix(beta): rename f", "");
    fixture.git(&["checkout", "-q", "main"]);
    let plan = plan_with(&fixture, &["--candidate", "next", "--changed", "HEAD"]).unwrap();
    expect(&plan, &[("beta", "0.2.0", "minor")]);
    let plan = plan_with(&fixture, &["--candidate", "next", "--changed", "HEAD~1"]).unwrap();
    expect(
        &plan,
        &[("alpha", "0.1.1", "patch"), ("beta", "0.2.0", "minor")],
    );
    let args = [
        "--candidate",
        "next",
        "--changed",
        "HEAD",
        "--max",
        "additive",
    ];
    let err = plan_with(&fixture, &args).unwrap_err();
    assert!(err.contains("beta 0.1.0 -> 0.2.0 is breaking"), "{err}");
}

/// A fixture whose workspace is in `rs/`, below the repository's root and its `snek.toml`.
fn nested(root: &str, crates: &[(&str, &str, &str)]) -> Fixture {
    let mut fixture = Fixture::new(root, crates);
    let top = fixture.root.clone();
    std::fs::create_dir(top.join("rs")).unwrap();
    fixture.git(&["mv", "Cargo.toml", "Cargo.lock", ".gitignore", "rs"]);
    for (name, ..) in crates {
        fixture.git(&["mv", name, "rs"]);
    }
    fixture.commit("chore: move the workspace", "");
    fixture.root = top.join("rs");
    fixture.publish();
    fixture
}

#[test]
fn a_nested_workspace_has_the_configuration_and_paths_of_its_repository() {
    let root = "[workspace.dependencies]\nalpha = { path = \"alpha\", version = \"0.1.0\" }\n[release]\npolicy = { default = \"fix\" }\n";
    let on_alpha = "[dependencies]\nalpha.workspace = true\n";
    let fixture = nested(
        root,
        &[
            ("alpha", "0.1.0", ""),
            ("beta", "0.1.0", on_alpha),
            ("solo", "0.1.0", ""),
        ],
    );
    fixture.check_api();
    assert_eq!(changed(&fixture, "HEAD"), [""; 0]);
    fixture.edit("solo/src/lib.rs", "pub fn renamed() {}\n");
    let err = plan_with(&fixture, &["--changed", "HEAD"]).unwrap_err();
    assert!(
        err.contains("solo 0.1.0 -> 0.2.0 is breaking, above its fix ceiling"),
        "{err}"
    );
    assert!(!err.contains("beta"), "{err}");
    fixture.git(&["checkout", "-q", "."]);
    // Its own root is not the repository's.
    let manifest = std::fs::read_to_string(fixture.root.join("Cargo.toml")).unwrap();
    fixture.edit(
        "Cargo.toml",
        &manifest.replace(
            "version = \"0.1.0\"",
            "version = \"0.1.0\", default-features = false",
        ),
    );
    assert_eq!(changed(&fixture, "HEAD"), ["alpha", "beta", "solo"]);
}

#[test]
fn only_the_root_snek_toml_configures_releases() {
    let refused = |fixture: &Fixture| fixture.run().unwrap_err();
    let fixture = Fixture::new(
        "[workspace.metadata.release]\npolicy = { default = \"fix\" }\n",
        &[("alpha", "0.1.0", "")],
    );
    let err = refused(&fixture);
    assert!(
        err.contains("[workspace.metadata.release] in Cargo.toml is refused"),
        "{err}"
    );

    let fixture = pair();
    fixture.edit("alpha/snek.toml", "[rs]\nexports = []\n");
    fixture.run().unwrap();
    fixture.edit(
        "alpha/snek.toml",
        "[release]\npolicy = { default = \"fix\" }\n",
    );
    let err = refused(&fixture);
    assert!(
        err.contains("alpha/snek.toml has a [release], which only the repository's root"),
        "{err}"
    );

    // One beside a nested workspace would hide the root's.
    let fixture = nested(
        "[release]\npolicy = { default = \"fix\" }\n",
        &[("alpha", "0.1.0", "")],
    );
    fixture.edit("snek.toml", "[release]\n");
    let err = refused(&fixture);
    assert!(
        err.contains("rs/snek.toml has a [release], which only the repository's root"),
        "{err}"
    );

    // The publisher will read its own table, and nothing else goes unread.
    let fixture = Fixture::new(
        "[release]\n[release.ffi]\nnpm = true\n",
        &[("alpha", "0.1.0", "")],
    );
    fixture.run().unwrap();
}

/// Else it could read, and cache for good, an API that the other wrote.
#[test]
fn a_plan_waits_for_another_that_documents_in_its_target_dir() {
    use std::io::{BufRead, BufReader, Read};
    let fixture = pair();
    fixture.check_api();
    fixture.edit("alpha/src/lib.rs", "pub fn g() {}\n");
    let folder = fixture.root.join("target/snek-release");
    std::fs::create_dir_all(&folder).unwrap();
    let held = std::fs::File::create(folder.join("plan.lock")).unwrap();
    held.lock().unwrap();
    let mut plan = fixture
        .command()
        .current_dir(&fixture.root)
        .args(["plan", "--index"])
        .arg(&fixture.index)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stderr = BufReader::new(plan.stderr.take().unwrap());
    let mut said = String::new();
    while !said.contains("waiting for another plan to release") {
        assert_ne!(
            stderr.read_line(&mut said).unwrap(),
            0,
            "it never waited: {said}"
        );
    }
    assert_eq!(documented(&fixture), [""; 0]);
    drop(held);
    stderr.read_to_string(&mut said).unwrap();
    assert!(plan.wait().unwrap().success(), "{said}");
    assert_eq!(documented(&fixture), ["alpha"]);
}

#[test]
fn a_missing_checker_says_how_to_get_it() {
    let fixture = pair();
    fixture.check_api();
    fixture.edit("alpha/src/lib.rs", "pub fn g() {}\n");
    let has = |dir: &PathBuf, tool: &str| dir.join(tool).is_file();
    let without = fixture_path().filter(|dir| !has(dir, "cargo-semver-checks"));
    let path = std::env::join_paths(without).unwrap();
    let err = fixture
        .run_with(|command| {
            command.env("PATH", path);
        })
        .unwrap_err();
    assert!(
        err.contains("cargo install --locked cargo-semver-checks"),
        "{err}"
    );
}
