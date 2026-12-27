//! Compile a hosted package and link it with the native runtime and optional Rust shims.
//! Run in the llvm dev shell. No theorem covers the compiler or these tools.

use mir2llvm::{Options, Target, hosted, tools, units};
use std::num::NonZeroUsize;
use std::path::Path;
use std::time::Duration;

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut args = args.as_slice();
    let sanitized = args.first().is_some_and(|it| it == "--asan");
    if sanitized {
        args = &args[1..];
    }
    let plain = args.first().is_some_and(|it| it == "--program");
    if plain {
        args = &args[1..];
    }
    let [source, entry, count, output, libraries @ ..] = args else {
        return Err(
            "usage: hosted [--asan] [--program] PROGRAM.json CRATE::main UNITS OUTPUT [LIBRARY...]"
                .into(),
        );
    };
    let entry = entry.to_str().ok_or("invalid function name")?;
    let count: NonZeroUsize = count
        .to_str()
        .and_then(|it| it.parse().ok())
        .ok_or("expected a positive number of units")?;
    let jobs = std::thread::available_parallelism().map_err(|it| it.to_string())?;
    let options = Options {
        is_sanitized: sanitized,
        target: Target::host().ok_or("unsupported host")?,
        ..Options::default()
    };
    let bytes = std::fs::read(source).map_err(|it| format!("{source:?}: {it}"))?;
    let program = if plain {
        rattle_ir::pkg::program(&bytes)?
    } else {
        rattle_ir::pkg::hosted(&bytes)?
    };
    eprintln!("Translating {entry} in {count} units");
    let mut modules = hosted::translate_units(&program, entry, &options, count)?;
    if modules.iter().any(|it| it.needs_wide) {
        modules.push(mir2llvm::wide(&options)?);
    }
    let folder = tempfile::tempdir().map_err(|it| it.to_string())?;
    let folder = folder.path();
    eprintln!("Compiling {entry} with up to {jobs} LLVM jobs");
    let objects = units::objects(&modules, folder, 2, &options, jobs, Duration::MAX)?;
    let runtime = tools::save(folder.join("runtime.c"), mir2llvm::RUNTIME)?;
    let hosted = tools::save(folder.join("hosted.c"), hosted::RUNTIME)?;
    let mut link = tools::clang(options.target);
    link.args(["-std=c23", "-O2", "-pthread"]);
    if !options.target.is_apple() {
        link.args(["-fuse-ld=lld", "-Wl,--build-id=sha1", "-ldl"]);
    }
    if sanitized {
        link.args(["-fsanitize=address,undefined", "-fno-sanitize-recover=all"]);
    }
    link.args(objects).arg(runtime).arg(hosted).args(libraries);
    link.args(["-lm", "-o"]).arg(Path::new(output));
    tools::run_within(&mut link, Duration::MAX)?;
    Ok(())
}
