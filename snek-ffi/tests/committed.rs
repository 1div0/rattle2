//! That Git has what `snek ffi` would write now: the lock of each library that has one, and what the C and C++ headers of the crate
//! of examples declare, for a review to read. Both need the crates' MIR, which `just fetch` gets.

#[path = "../replay/by_language.rs"]
mod by_language;
#[path = "../replay/refused.rs"]
mod refused;

use snek_ffi::go;
use snek_ffi::lock::FILE;
use snek_ffi::native;
use snek_ffi::python;
use snek_ffi::rattle::names::Names;
use snek_ffi::{Caller, Library};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Each folder below this one that has a lock.
fn locked(folder: &Path, found: &mut Vec<PathBuf>) {
    if folder.join(FILE).exists() {
        found.push(folder.to_path_buf());
    }
    for it in fs::read_dir(folder).expect("a folder") {
        let it = it.expect("an entry").path();
        if it.is_dir() && it.file_name().is_none_or(|it| it != "mir") {
            locked(&it, found);
        }
    }
}

#[test]
fn locks() {
    let mut folders = Vec::new();
    locked(Path::new("../rattle"), &mut folders);
    assert!(!folders.is_empty());
    // A library of several crates.
    assert!(Path::new("../ffi").join(FILE).exists());
    folders.push("../ffi".into());
    for folder in folders {
        let library = snek_ffi::read(&folder, Caller::C).unwrap_or_else(|error| panic!("{error}"));
        let committed = fs::read_to_string(folder.join(FILE)).expect("the lock");
        assert!(
            committed == library.lock().text().expect("a text"),
            "{} isn't of this MIR: run `snek ffi {} --lang c --lock`",
            folder.join(FILE).display(),
            folder.file_name().unwrap_or_default().display()
        );
    }
}

fn boundary(caller: Caller, put_back: Option<&str>) -> Result<Library, String> {
    snek_ffi::read_with(Path::new("../rattle/boundary"), caller, put_back)
}

/// Each shape that no crate of ours needs is refused by its name, with the MIR of a function that has it.
#[test]
fn shapes_that_no_language_gets() {
    for (path, why) in refused::REFUSED {
        let error = boundary(Caller::Python, Some(path)).err();
        let error = error.unwrap_or_else(|| panic!("{path} isn't refused"));
        assert!(error.contains(why), "{path}: {error}");
    }
}

/// The generators refuse what `snek.toml` says that they have no way to write, each by its name.
#[test]
fn shapes_that_one_caller_does_not_get() {
    let mut names = Names::default();
    for it in ["boundary", "clock", "codec", "parcel"] {
        let folder = Path::new("../rattle").join(it);
        names.add(it, &folder).expect("a library");
    }
    let folder = Path::new("../rattle/boundary");
    for caller in [Caller::C, Caller::Python] {
        let all = snek_ffi::refused(folder, caller).expect("a list");
        let write = |put_back| {
            let library = boundary(caller, put_back)?;
            match caller {
                Caller::C => snek_ffi::crossing(&library, &names),
                Caller::Python => python::crossing(&library, &names),
                Caller::Kotlin => snek_ffi::kotlin::crossing(&library, &names),
                Caller::JavaScript => native::crossing(&library, &names),
            }
        };
        assert!(write(None).is_ok(), "{:?}", write(None).err());
        let own = all
            .iter()
            .filter(|it| refused::REFUSED.iter().all(|(path, _)| path != it));
        // A language gets this one, but nobody has a `Loan` then.
        for path in own.filter(|it| *it != "boundary::owned::returned") {
            let error = write(Some(path.as_str())).err();
            let error = error.unwrap_or_else(|| panic!("{path} isn't refused"));
            let why = path.rsplit("::").next().unwrap_or_default();
            assert!(error.contains(why), "{path}: {error}");
        }
    }
}

/// Go refuses what it has no binding for by its name too, and nothing else of all shapes.
#[test]
fn shapes_that_go_refuses() {
    let library = boundary(Caller::C, None).unwrap_or_else(|error| panic!("{error}"));
    let refused = by_language::refused_by("go");
    let error = go::files_without(&library, refused).err();
    assert!(error.is_none(), "{error:?}");
    for path in refused {
        let others: Vec<&str> = refused.iter().copied().filter(|it| it != path).collect();
        let error = go::files_without(&library, &others).err();
        let error = error.unwrap_or_else(|| panic!("{path} isn't refused in Go"));
        assert!(error.contains(path), "{path}: {error}");
    }
}

/// Each shape that JavaScript has no binding for is refused by its function, whether the package is for Node or for React Native.
#[test]
fn shapes_that_javascript_refuses() {
    let library = boundary(Caller::JavaScript, None).unwrap_or_else(|error| panic!("{error}"));
    let error = native::node(&library).expect_err("a refusal");
    let own = native::react::files(&library).expect_err("a refusal");
    assert_eq!(error, own);
    for (function, why) in [
        ("Sample::raise", "it changes a plain value in place"),
        ("Message::new", "it has an array"),
        ("count_if", "it takes a callback"),
        ("reverse", "it changes a list of JavaScript's in place"),
        (
            "after",
            "it borrows a list of other than bytes from JavaScript",
        ),
        ("joined", "it takes a borrow in another value"),
    ] {
        let line = format!("no native binding for boundary::{function}: {why}");
        assert!(error.lines().any(|it| it == line), "{line}\n{error}");
    }
}

/// Both packages have one API, and the module of JSI has a name of its library's wherever two could clash.
#[test]
fn react_native_has_the_api_of_node() {
    let library = snek_ffi::read(Path::new("../rattle/slab"), Caller::JavaScript)
        .unwrap_or_else(|error| panic!("{error}"));
    let node = native::node(&library).expect("a package");
    let react = native::react::files(&library).expect("a package");
    let text = |files: &snek_ffi::Files, path: &str| {
        let found = files.iter().find(|it| it.0 == path);
        found.unwrap_or_else(|| panic!("no {path}")).1.clone()
    };
    for path in ["index.d.ts", "index.json"] {
        assert_eq!(text(&node, path), text(&react, path), "{path}");
    }
    for (path, text) in &react {
        for name in ["LIBRARY", "MODULE", "PACKAGE", "PLAIN"] {
            assert!(
                !path.contains(name) && !text.contains(name),
                "{path} has {name}"
            );
        }
    }
    let module = text(&react, "cpp/slab_jsi.cpp");
    assert!(module.contains("#define SNEK_NAME(name) slab_##name"));
}

/// The crates in rattle/ that have a library for others, with those below them.
fn all_names() -> Names {
    let mut names = Names::default();
    let mut left = vec![PathBuf::from("../rattle")];
    while let Some(folder) = left.pop() {
        for it in fs::read_dir(folder).expect("a folder") {
            let it = it.expect("an entry").path();
            if it.join("src/lib.rt").exists() {
                let name = it.file_name().and_then(|it| it.to_str());
                names.add(name.expect("a name"), &it).expect("a library");
            } else if it.is_dir() && !it.join("src").exists() {
                left.push(it);
            }
        }
    }
    names
}

/// The functions that Rattle proves for C, CPython, JNI and Node-API are what `snek ffi` writes now, and no body has an `unsafe`: what each of the runtime's types
/// promises then holds, whatever is written here. For Node-API it is two, which say how long what an import gives is there, as an import
/// has no name for that.
#[test]
fn glue() {
    let names = all_names();
    let c = [
        "rattle/boundary",
        "rattle/kept",
        "rattle/lent",
        "rattle/moq_wire",
        "rattle/slab",
        "ffi",
        "snek-ffi/replay/sessions",
    ];
    let python = [
        "rattle/boundary",
        "rattle/moq_wire",
        "rattle/slab",
        "rattle/waits",
        "ffi",
    ];
    let kotlin = [
        "ffi",
        "rattle/slab",
        "rattle/moq_auth",
        "rattle/moq_wire",
        "rattle/moq_track",
        "snek-ffi/kotlin/gates",
    ];
    let all = (c.map(|it| (it, "c", Caller::C)).into_iter())
        .chain(python.map(|it| (it, "python", Caller::Python)))
        .chain(kotlin.map(|it| (it, "kotlin", Caller::Kotlin)))
        .chain(
            ["rattle/kept", "rattle/moq_wire", "rattle/slab"]
                .map(|it| (it, "node", Caller::JavaScript)),
        );
    for (given, language, caller) in all {
        let library = snek_ffi::read(&Path::new("..").join(given), caller)
            .unwrap_or_else(|error| panic!("{error}"));
        let (own, files) = match language {
            "c" => (
                snek_ffi::rattle::crate_of(&library.name),
                snek_ffi::crossing(&library, &names),
            ),
            "node" => (
                snek_ffi::rattle::node::crate_of(&library.name),
                native::crossing(&library, &names),
            ),
            "kotlin" => (
                snek_ffi::kotlin::crate_of(&library.name),
                snek_ffi::kotlin::crossing(&library, &names),
            ),
            _ => (
                snek_ffi::rattle::python::crate_of(&library.name),
                python::crossing(&library, &names),
            ),
        };
        let files = files.unwrap_or_else(|error| panic!("{error}"));
        let mut folders = BTreeSet::new();
        for (path, text) in &files {
            let path = Path::new("../rattle").join(path);
            let given = given.trim_start_matches("rattle/");
            assert!(
                fs::read_to_string(&path).is_ok_and(|it| it == *text),
                "{} isn't what is written now: run `snek ffi {given} --lang {language}`, then `just mir --upload {own}`",
                path.display(),
            );
            if path
                .extension()
                .is_some_and(|it| it == "rt" || it == "antt")
            {
                folders.insert(path.parent().expect("a folder").to_path_buf());
            }
        }
        // Not a file that nothing writes any more either.
        for it in folders
            .iter()
            .flat_map(|it| fs::read_dir(it).expect("a folder"))
        {
            let path = it.expect("an entry").path();
            let is_written = |(it, _): &(String, String)| path == Path::new("../rattle").join(it);
            assert!(
                files.iter().any(is_written),
                "{} is left over",
                path.display()
            );
            // CPython's own functions, or Node-API's, take the place of these, and `mir2llvm` refuses what only they may call.
            if path.file_name().is_some_and(|it| it == "models.rt") {
                continue;
            }
            let text = fs::read_to_string(&path).expect("a source");
            for (number, line) in text.lines().enumerate() {
                let is_said = [
                    "pub unsafe fn ",
                    "#[unsafe(defines(",
                    "unsafe extern \"Rattle\" {",
                ]
                .iter()
                .any(|it| line.starts_with(it));
                let code = line.split("//").next().unwrap_or_default();
                // The declaration of an import has no body.
                let is_said = is_said
                    || (line.starts_with("    pub unsafe fn ") && line.ends_with(';'))
                    || ["value(env, js)", "store(env, it)"]
                        .iter()
                        .any(|it| code.trim() == format!("unsafe {{ {own}_raw::{it} }}"));
                assert!(
                    is_said || !code.contains("unsafe"),
                    "{}:{} may forge what the types promise",
                    path.display(),
                    number + 1
                );
            }
        }
    }
}

#[test]
fn surface() {
    let library = boundary(Caller::C, None).unwrap_or_else(|error| panic!("{error}"));
    let outlines = [
        ("c", "h", library.outline()),
        ("cpp", "hpp", snek_ffi::cpp::outline(&library)),
    ];
    for (language, extension, outline) in outlines {
        let file = format!("surface/boundary.{extension}");
        let committed = fs::read_to_string(&file).expect("the surface");
        assert!(
            committed == outline.expect("an outline"),
            "snek-ffi/{file} isn't what {language} gets now: run \
             `cargo run -p snek-ffi --example replay -- --outline {language} rattle/boundary >snek-ffi/{file}`"
        );
    }
}

/// The leaf facts of real functions, as `(no_foreign_callback, no_block)`.
#[test]
fn leaves() {
    let library = boundary(Caller::C, None).unwrap_or_else(|error| panic!("{error}"));
    let expected = [
        ("mask", (true, true), "it only computes"),
        ("Journal::push", (true, false), "it allocates"),
        (
            "Vault::deposit",
            (false, false),
            "it takes a lock, so nothing proves that it ends",
        ),
        ("remaining", (false, false), "a stand-in has the clock"),
        ("count_if", (false, false), "it calls back"),
        (
            "halvings",
            (false, false),
            "Rattle doesn't know that it always ends",
        ),
    ];
    for (name, facts, why) in expected {
        let mut all = library.api.all().map(|(_, it)| it);
        let it = all.find(|it| it.path[1..].join("::") == name).expect(name);
        assert_eq!(
            (it.no_foreign_callback, it.no_block),
            facts,
            "{name}: {why}"
        );
    }
}
