use super::*;

/// A cache with a bundle that has this in its compiler, and pins for it.
fn bundled(folder: &Path, compiler: &str) -> (PathBuf, Pins) {
    let made = folder.join("made/stdlib");
    fs::create_dir_all(&made).unwrap();
    fs::write(made.join("rattle"), compiler).unwrap();
    fs::write(made.join(STDLIB_MANIFEST), inventory(&made).unwrap()).unwrap();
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
        mir_url: None,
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
    let (bundle, mut pins) = bundled(folder.path(), "compiler");
    fs::create_dir_all(&pins.checkout).unwrap();
    fs::rename(folder.path().join("made/stdlib"), &pins.stdlib).unwrap();
    fs::copy(bundle, pins.stdlib.with_extension("tar.zst")).unwrap();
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

#[test]
fn a_changed_library_is_damage() {
    let folder = tempfile::tempdir().unwrap();
    let made = folder.path().join("made/stdlib");
    fs::create_dir_all(made.join("checked_logic")).unwrap();
    fs::create_dir_all(made.join("crates")).unwrap();
    fs::write(made.join("checked_logic/A.antt"), "a").unwrap();
    fs::write(made.join("crates/core.theorem"), "t").unwrap();
    let (bundle, pins) = bundled(folder.path(), "compiler");
    let root = folder.path().join("rattle");
    let stdlib = root.join(format!("commit/stdlib-{}", pins.stdlib_hash));
    fs::create_dir_all(stdlib.parent().unwrap()).unwrap();
    fs::rename(&made, &stdlib).unwrap();
    fs::copy(&bundle, stdlib.with_extension("tar.zst")).unwrap();
    let damage = || {
        let mut damaged = Vec::new();
        verify_cached(&root, &mut damaged).unwrap();
        damaged
    };
    assert!(damage().is_empty(), "{:?}", damage());

    for name in ["checked_logic/A.antt", "crates/core.theorem"] {
        let path = stdlib.join(name);
        let was = fs::read(&path).unwrap();
        fs::write(&path, "x").unwrap();
        assert_eq!(damage().len(), 1, "{name}");
        // A manifest that agrees with the change isn't the one that the archive has.
        let manifest = fs::read(stdlib.join(STDLIB_MANIFEST)).unwrap();
        fs::write(stdlib.join(STDLIB_MANIFEST), inventory(&stdlib).unwrap()).unwrap();
        assert_eq!(damage().len(), 1, "{name}");
        fs::write(stdlib.join(STDLIB_MANIFEST), manifest).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(damage().len(), 1, "{name} is gone");
        // Even one to the right bytes, as whoever owns those can change them later.
        #[cfg(unix)]
        {
            let elsewhere = folder.path().join("elsewhere");
            fs::write(&elsewhere, &was).unwrap();
            std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
            assert_eq!(damage().len(), 1, "{name} is a link");
            fs::remove_file(&path).unwrap();
        }
        fs::write(&path, was).unwrap();
        assert!(damage().is_empty());
    }
    // Nothing reads what an unpacking left when it ended early.
    fs::create_dir(stdlib.with_extension("tmp")).unwrap();
    assert!(damage().is_empty());
    fs::write(stdlib.join("crates/more.theorem"), "").unwrap();
    assert_eq!(damage().len(), 1);
}
