//! The package of React Native: a TurboModule in C++ that installs the native functions by JSI. They are those of the Node-API addon, and
//! [`JSI`] has the functions of Node-API that it calls. So no code of a library's is C++, and all that is proven of the addon holds here
//! if that file does what Node does.

use crate::native::{Native, RUNTIME};
use crate::package::{Files, Library};
use crate::typescript as ts;

type Result<T> = std::result::Result<T, String>;

/// Node-API over JSI, which each package has a copy of.
pub const JSI: &str = include_str!("react/cpp/snek_jsi.hpp");

const ENGINE: &str = include_str!("react/engine.js");

/// Each has `LIBRARY`, `MODULE`, `PACKAGE` or `PLAIN` where its library's names go, also in its path.
const FILES: &[(&str, &str)] = &[
    ("package.json", include_str!("react/package.json")),
    ("index.js", include_str!("react/index.js")),
    (
        "specs/NativeMODULE.ts",
        include_str!("react/specs/NativeMODULE.ts"),
    ),
    ("cpp/LIBRARY_jsi.h", include_str!("react/cpp/LIBRARY_jsi.h")),
    (
        "cpp/LIBRARY_jsi.cpp",
        include_str!("react/cpp/LIBRARY_jsi.cpp"),
    ),
    (
        "cpp/MODULEModule.h",
        include_str!("react/cpp/MODULEModule.h"),
    ),
    (
        "cpp/MODULEModule.cpp",
        include_str!("react/cpp/MODULEModule.cpp"),
    ),
    (
        "ios/MODULEOnLoad.mm",
        include_str!("react/ios/MODULEOnLoad.mm"),
    ),
    (
        "android/CMakeLists.txt",
        include_str!("react/android/CMakeLists.txt"),
    ),
    (
        "react-native.config.cjs",
        include_str!("react/react-native.config.cjs"),
    ),
    ("MODULE.podspec", include_str!("react/MODULE.podspec")),
    (
        "libs/LIBRARY.xcframework/Info.plist",
        include_str!("react/Info.plist"),
    ),
];

/// What a library is called in its package.
pub(super) struct Names<'a> {
    library: &'a str,
    /// React Native's module: `SnekMoqWire` for `moq_wire`.
    module: String,
    /// The name that a program imports, as `snek js` and Node have it, but that npm takes no capitals.
    package: String,
    /// In a package of Java's.
    plain: String,
}

impl<'a> Names<'a> {
    pub fn new(library: &'a str) -> Result<Self> {
        let is_name = |it: u8| it.is_ascii_alphanumeric() || it == b'_';
        let is_word = library.starts_with(|it: char| it.is_ascii_alphabetic());
        if !is_word || !library.bytes().all(is_name) {
            return Err(format!("no name in C++ can start with {library:?}"));
        }
        let words = library.split('_').map(|it| {
            let mut all = it.chars();
            let first = all.next().map(|it| it.to_ascii_uppercase());
            first.into_iter().chain(all).collect::<String>()
        });
        Ok(Names {
            library,
            module: "Snek".to_string() + &words.collect::<String>(),
            package: library.to_lowercase(),
            plain: library.replace('_', "").to_lowercase(),
        })
    }
}

/// A template with those names.
pub(super) fn own(text: &str, names: &Names) -> String {
    text.replace("LIBRARY", names.library)
        .replace("MODULE", &names.module)
        .replace("PACKAGE", &names.package)
        .replace("PLAIN", &names.plain)
}

/// The package but for its libraries, which `snek c --react-native` writes to `libs/TARGET` for Android, and to
/// `libs/LIBRARY.xcframework/TARGET` for iOS.
pub fn files(library: &Library) -> Result<Files> {
    let names = &Names::new(&library.name)?;
    let native = Native::new(&library.api, &library.sources)?;
    let [table, declarations] = native.described()?;
    let mut files: Files = vec![
        ("index.json".into(), table),
        ("index.d.ts".into(), declarations),
        ("native.js".into(), replaced(RUNTIME, SHARED)?),
        ("shared.js".into(), replaced(ts::SHARED, UTF8)?),
        ("engine.js".into(), ENGINE.into()),
        ("cpp/snek_jsi.hpp".into(), JSI.into()),
    ];
    files.extend(
        FILES
            .iter()
            .map(|(path, text)| (own(path, names), own(text, names))),
    );
    Ok(files)
}

/// Metro takes a `.mjs` only from an app that asks for it.
const SHARED: [&str; 2] = ["\"./shared.mjs\"", "\"./shared.js\""];

/// Hermes has no decoder that refuses what isn't UTF-8.
const UTF8: [&str; 2] = [
    "const utf8 = new TextDecoder(\"utf-8\", { fatal: true, ignoreBOM: true });\n",
    "import { utf8 } from \"./engine.js\";\n",
];

pub(super) fn replaced(text: &str, [from, to]: [&str; 2]) -> Result<String> {
    match text.matches(from).count() {
        1 => Ok(text.replace(from, to)),
        _ => Err(format!("the JavaScript has not one {from}")),
    }
}
