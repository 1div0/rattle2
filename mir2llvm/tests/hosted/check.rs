//! The parts of the hosted ABI that the standard library fixture cannot observe directly.

use crate::kit::tools;
use mir2llvm::{Facts, Options, hosted};
use std::num::NonZeroUsize;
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

/// Asks for memory that no system has and never uses it, in a whole program. Each has to fail, also where LLVM sees all of the runtime.
pub fn stops(folder: &Path, level: u32) -> Result<String, String> {
    let main = "
fn stops::main() -> u8 {
    term t0 = u8
    let _0: non_null
    let _1: bool
    with_storage _0: t0 {
        _1 = call \"stops::has_room\"(_0, 4611686018427387904:usize)
        cond _1 { return 1:u8 } else {}
        _1 = call \"stops::has_zeros\"(_0, 4611686018427387904:usize)
        cond _1 { return 2:u8 } else {}
        _1 = call \"stops::has_page\"(_0, 4611686018427387904:usize)
        cond _1 { return 3:u8 } else {}
        _1 = call \"stops::has_room\"(_0, 8:usize)
        cond _1 { return 0:u8 } else { return 4:u8 }
    }
}
";
    let program = rattle_ir::parse::parse(&(include_str!("../stops.mir").to_owned() + main))?;
    let options = Options {
        target: tools::host(),
        facts: Facts::ALL,
        ..Options::default()
    };
    for count in [1, 2] {
        let count = NonZeroUsize::new(count).ok_or("no units")?;
        let units = hosted::translate_units(&program, "stops::main", &options, count)?;
        let work = folder.join(format!("{count}"));
        let objects = hosted::objects(&units, &work, level, &options, count, tools::LIMIT)?;
        if level >= 2 && count.get() > 1 {
            assert_eq!(
                objects.len(),
                1,
                "optimized multi-unit hosted builds use ThinLTO"
            );
        }
        let runtime = tools::save(work.join("hosted.c"), hosted::RUNTIME)?;
        let program = work.join("stops");
        let mut clang = tools::clang(options.target);
        clang
            .args(["-std=c23", "-O2", "-fPIE", "-pthread"])
            .arg(runtime);
        clang.args(objects).args(["-lm", "-o"]).arg(&program);
        tools::run(&mut clang)?;
        tools::run(&mut Command::new(&program)).map_err(|it| format!("{count} units: {it}"))?;
    }
    Ok(String::new())
}
