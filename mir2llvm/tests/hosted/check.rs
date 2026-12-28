//! The parts of the hosted ABI that the standard library fixture cannot observe directly.

use crate::kit::tools;
use std::path::Path;
use std::process::Command;

pub fn check(folder: &Path) -> Result<String, String> {
    std::fs::create_dir_all(folder).map_err(|it| it.to_string())?;
    // Whoever links the runtime may have a compiler without C23.
    for (standard, sanitize) in [("c17", false), ("c23", false), ("c23", true)] {
        run(folder, standard, sanitize)?;
    }
    Ok(String::new())
}

fn run(folder: &Path, standard: &str, sanitize: bool) -> Result<(), String> {
    let work = tempfile::tempdir_in(folder).map_err(|it| it.to_string())?;
    let folder = work.path();
    tools::save(folder.join("hosted.c"), mir2llvm::hosted::RUNTIME)?;
    let test = tools::save(folder.join("test.c"), include_str!("test.c"))?;
    let program = folder.join("check");
    let mut clang = tools::clang(tools::host());
    clang.args([&format!("-std={standard}"), "-O2", "-Wall", "-Wextra"]);
    clang.args(["-Werror", "-pthread"]);
    if sanitize {
        clang.args(["-fsanitize=address,undefined", "-fno-sanitize-recover=all"]);
    }
    tools::run(clang.arg(test).arg("-o").arg(&program))?;
    let output = tools::run(
        Command::new(program)
            .current_dir(folder)
            .env_clear()
            .env("HOSTED", "a=b")
            .arg("two words"),
    )?;
    if output != "worker exit\nworker exit\nmain exit\n" {
        return Err(format!("unexpected thread destructors: {output:?}"));
    }
    Ok(())
}
