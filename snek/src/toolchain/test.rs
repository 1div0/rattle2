use super::*;

/// A cache with a bundle that has this in its compiler, and pins for it.
fn bundled(folder: &Path, compiler: &str) -> (PathBuf, Pins) {
    let made = folder.join("made/stdlib");
    fs::create_dir_all(&made).unwrap();
    fs::write(made.join("rattle"), compiler).unwrap();
    let tar = folder.join("stdlib.tar");
    let mut archive = tar::Builder::new(File::create(&tar).unwrap());
    archive.append_dir_all("stdlib", &made).unwrap();
    archive.finish().unwrap();
    let bundle = folder.join("stdlib.tar.zst");
    let packed = zstd::encode_all(&fs::read(tar).unwrap()[..], 1).unwrap();
    fs::write(&bundle, &packed).unwrap();
    let pins = Pins {
        commit: "0".repeat(40),
        compiler: Digest::of(compiler.as_bytes()),
        stdlib_hash: Digest::of(&packed).to_string(),
        stdlib_url: None,
        stdlib: folder.join("cache/stdlib-0"),
        checkout: folder.join("cache/src"),
        shell: String::new(),
    };
    (bundle, pins)
}

#[test]
fn a_bundle_needs_its_pinned_hash() {
    let folder = tempfile::tempdir().unwrap();
    let (bundle, pins) = bundled(folder.path(), "compiler");
    let work = folder.path().join("work");
    fs::create_dir(&work).unwrap();
    unpack(&bundle, &pins, &work).unwrap();
    assert_eq!(fs::read(work.join("stdlib/rattle")).unwrap(), b"compiler");

    let (other, _) = bundled(folder.path(), "another");
    fs::remove_dir_all(work.join("stdlib")).unwrap();
    let refused = unpack(&other, &pins, &work).unwrap_err().to_string();
    assert!(refused.contains("not the pinned"), "{refused}");
    assert!(!work.join("stdlib").exists());
}

#[test]
fn what_another_run_put_in_place_stays() {
    let folder = tempfile::tempdir().unwrap();
    let [ours, theirs] = ["ours", "theirs"].map(|it| folder.path().join(it));
    for it in [&ours, &theirs] {
        fs::create_dir(it).unwrap();
        fs::write(it.join("file"), it.file_name().unwrap().as_encoded_bytes()).unwrap();
    }
    settle(&ours, &theirs).unwrap();
    assert_eq!(fs::read(theirs.join("file")).unwrap(), b"theirs");
    settle(&ours, &folder.path().join("free")).unwrap();
    assert!(!ours.exists());
    assert!(settle(&ours, &folder.path().join("none")).is_err());
}

#[test]
fn a_bundle_that_is_here_needs_the_pinned_compiler() {
    let folder = tempfile::tempdir().unwrap();
    let (_, mut pins) = bundled(folder.path(), "compiler");
    fs::create_dir_all(&pins.stdlib).unwrap();
    fs::create_dir_all(&pins.checkout).unwrap();
    fs::write(pins.stdlib.join("rattle"), "compiler").unwrap();
    let store = Store::open(folder.path(), std::time::SystemTime::now()).unwrap();
    fetch(&pins, &store).unwrap();
    assert!(
        folder
            .path()
            .join(format!("rattle/{}.used", pins.commit))
            .is_file()
    );
    pins.compiler = Digest::of(b"another");
    let refused = fetch(&pins, &store).unwrap_err().to_string();
    assert!(refused.contains("not the pinned"), "{refused}");
}

#[cfg(unix)]
#[test]
fn setup_names_every_program_that_is_missing() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let (_, pins) = bundled(folder.path(), "compiler");
    let bin = folder.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let refused = |is_proving| {
        check_programs(&pins, is_proving, bin.as_os_str())
            .err()
            .map(|it| it.to_string())
            .unwrap_or_default()
    };
    let named = |said: &str| ["`curl`,", "`git`,", "`cc`,"].map(|it| said.contains(it));
    assert_eq!(named(&refused(true)), [true, true, true]);
    assert!(refused(true).contains("build-essential"));
    // Only the native runner needs a C compiler.
    assert_eq!(named(&refused(false)), [true, true, false]);

    for name in ["curl", "git", "cc"] {
        fs::write(bin.join(name), "").unwrap();
    }
    // What can't run is no program.
    assert_eq!(named(&refused(true)), [true, true, true]);
    let allow = |name: &str| {
        fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    };
    allow("curl");
    allow("git");
    assert_eq!(named(&refused(true)), [false, false, true]);
    assert_eq!(refused(false), "");
    allow("cc");
    assert_eq!(refused(true), "");

    // What is here is neither downloaded nor cloned again.
    fs::create_dir_all(&pins.stdlib).unwrap();
    fs::create_dir_all(&pins.checkout).unwrap();
    check_programs(&pins, false, OsStr::new("")).unwrap();
}
