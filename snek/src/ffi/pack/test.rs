use super::{LANGUAGES, check_release, is_incompatible, kinds, parsed};
use snek_ffi::lock::Lock;
use std::fs;
use std::path::Path;
use std::process::Command;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn only_a_new_series_is_incompatible() -> Tested {
    for (old, new, expected) in [
        ("0.2.3", "0.3.0", true),
        ("0.2.3", "0.2.4", false),
        ("0.2.3", "0.1.9", false),
        ("0.0.1", "0.0.2", true),
        ("1.2.3", "1.3.0", false),
        ("1.2.3", "2.0.0", true),
        ("0.9.0", "1.0.0", true),
        ("1.0.0", "2.0.0-rc.1", true),
        ("1.0.0", "1.1.0-rc.1", false),
        ("1.0.0", "1.0.0", false),
    ] {
        let is = is_incompatible(&parsed(old)?, &parsed(new)?);
        assert_eq!(is, expected, "{old} to {new}");
    }
    Ok(())
}

#[test]
fn every_native_language_has_a_library() {
    for language in LANGUAGES {
        assert!(!kinds(language).is_empty());
        assert!(kinds(language).iter().all(|it| !it.targets.is_empty()));
    }
}

fn git(root: &Path, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let own = [
        "-c",
        "user.name=test",
        "-c",
        "user.email=test@example.com",
        "-c",
        "commit.gpgsign=false",
        "-c",
        "tag.gpgsign=false",
    ];
    let output = Command::new("git")
        .args(own)
        .args(args)
        .current_dir(root)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

/// `slab` in a repository of its own, whose first commit exports a function that it has no more.
#[test]
fn a_break_is_of_the_last_release_and_not_of_the_last_commit() -> Tested {
    let slab = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rattle/slab");
    let made = tempfile::tempdir()?;
    let root = made.path();
    let folder = root.join("rattle/slab");
    copy(&slab, &folder)?;
    let manifest = root.join("Cargo.toml");
    let api = folder.join("api.json");
    let now = fs::read_to_string(&api)?;
    let mut old: serde_json::Value = serde_json::from_str(&now)?;
    let functions = old["api"]["functions"]
        .as_array_mut()
        .ok_or("no functions")?;
    let mut one = functions.first().ok_or("no function")?.clone();
    one["path"] = serde_json::json!(["slab", "gone"]);
    functions.push(one);
    let versioned = |it: &str| {
        fs::write(
            &manifest,
            format!("[package]\nname = \"slab\"\nversion = \"{it}\"\n"),
        )
    };
    let checked = |version: &str, baseline: Option<&str>| {
        check_release(
            root,
            &folder,
            &manifest,
            version,
            "slab",
            baseline.map(Into::into),
            || Lock::read(&now).map_err(|it| anyhow::anyhow!(it)),
        )
    };

    git(root, &["init", "-q"])?;
    versioned("0.1.0")?;
    fs::write(&api, old.to_string())?;
    git(root, &["add", "-A"])?;
    git(root, &["commit", "-qm", "released"])?;
    let released = git(root, &["rev-parse", "HEAD"])?;
    fs::write(&api, &now)?;
    git(root, &["commit", "-qam", "break it"])?;
    // Which has the same `api.json` as the commit before.
    versioned("0.1.1")?;
    git(root, &["commit", "-qam", "bump it"])?;

    // No release, nothing to break.
    checked("0.1.1", None)?;
    let refused = checked("0.1.1", Some(&released))
        .err()
        .ok_or("it took a break")?;
    assert!(refused.to_string().contains("slab_gone"), "{refused}");
    checked("0.2.0", Some(&released))?;

    git(root, &["tag", "slab-ffi-v0.1.0", &released])?;
    assert!(checked("0.1.1", None).is_err());
    checked("0.2.0", None)?;
    // The higher version is the last release, whatever the order of the names.
    git(root, &["tag", "slab-ffi-v0.10.0", "HEAD"])?;
    git(root, &["tag", "slab-ffi-v0.9.0", &released])?;
    checked("0.10.1", None)?;

    // What nothing describes may be anything.
    git(root, &["rm", "-q", "--cached", "rattle/slab/api.json"])?;
    git(root, &["commit", "-qm", "without a lock"])?;
    git(root, &["tag", "slab-ffi-v0.11.0"])?;
    assert!(checked("0.11.1", None).is_err());
    checked("0.12.0", None)?;
    Ok(())
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for it in fs::read_dir(from)? {
        let it = it?;
        match it.path().is_dir() {
            true => copy(&it.path(), &to.join(it.file_name()))?,
            false => fs::copy(it.path(), to.join(it.file_name())).map(drop)?,
        }
    }
    Ok(())
}
