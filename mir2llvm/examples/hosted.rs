//! Compile a hosted package and link it with the native runtime and optional Rust shims.
//! Run in the llvm dev shell. No theorem covers the compiler or these tools.
//!
//! `--musl ROOT` links a static executable that needs no library or loader of the host. ROOT is a folder with musl's `include` and
//! `lib`, with `lib/libclang_rt.builtins.a`, and with `lib/malloc.o`, an allocator, as `MIR2LLVM_MUSL` in that shell.

use mir2llvm::{Options, Target, hosted, tools, units};
use std::num::NonZeroUsize;
use std::path::Path;
use std::process::Command;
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
    let musl = match args {
        [flag, root, rest @ ..] if flag == "--musl" => {
            args = rest;
            Some(Path::new(root))
        }
        _ => None,
    };
    let [source, entry, count, output, libraries @ ..] = args else {
        return Err("usage: hosted [--asan] [--program] [--musl ROOT] PROGRAM.json CRATE::main UNITS OUTPUT [LIBRARY...]".into());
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
    if let Some(root) = musl {
        if sanitized || options.target.is_apple() {
            return Err("--musl links neither a sanitizer nor for macOS".into());
        }
        let mut link = static_link(root, &options);
        link.args(objects).arg(runtime).arg(hosted).args(libraries);
        // Before `libc.a`, whose own `malloc` is then left out.
        link.arg(root.join("lib/malloc.o"));
        // Its own `libc.a` has the threads and the math too.
        link.arg(root.join("lib/libc.a"));
        link.arg(root.join("lib/libclang_rt.builtins.a"));
        link.arg(root.join("lib/crtn.o")).arg("-o").arg(output);
        tools::run_within(&mut link, Duration::MAX)?;
        return Ok(());
    }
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

/// `clang` with musl alone, and nothing of the host. The start files go first and `crtn.o` last.
fn static_link(root: &Path, options: &Options) -> Command {
    let plain = std::env::var_os("MIR2LLVM_CLANG").unwrap_or("clang".into());
    let mut link = Command::new(plain);
    let triple = options.target.triple().replace("-gnu", "-musl");
    link.args(["-target", &triple, "-std=c23", "-O2", "-static"]);
    link.args(["-nostdlibinc", "-isystem"])
        .arg(root.join("include"));
    // AnTT names its cache by the build id.
    link.args(["-fuse-ld=lld", "-nostdlib", "-Wl,--build-id=sha1"]);
    link.args(["crt1.o", "crti.o"].map(|it| root.join("lib").join(it)));
    link
}
