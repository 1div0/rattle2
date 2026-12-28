//! Links modules and the runtime to one, so that LLVM sees into every call between them before it makes the code.
//!
//! Then it could also see that nothing needs a block of memory, and take the allocation as one that worked. `fallible_allocations` lets
//! a program count on the error of a size that no system has, so LLVM may not know C's allocator as such: see [`OPAQUE`].

use crate::tools::{self, Image, run_within, save};
use crate::{Options, RUNTIME, Target};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// The functions of C's allocator that LLVM takes to be nothing but calls to the system. `clang` marks each call of these in the runtime as
/// `nobuiltin`, which it stays where LLVM inlines it. LLVM inlines such a function only into one with the same attributes, so ours have
/// them too.
pub(crate) const OPAQUE: [&str; 4] = ["malloc", "calloc", "realloc", "free"];

/// Writes the runtime here, and gives what compiles it to IR, as text for [`settle`].
pub(crate) fn runtime(
    source: &Path,
    options: &Options,
    image: Image,
    output: &Path,
) -> Result<Command, String> {
    save(source.to_path_buf(), RUNTIME)?;
    let (target, is_sanitized) = (options.target, options.is_sanitized);
    Ok(tools::compile_runtime(
        source,
        target,
        is_sanitized,
        image,
        &OPAQUE,
        output,
    ))
}

/// Has the runtime be for the same processor as a module of ours that names none. `clang` takes a newer one for most targets, and LLVM
/// inlines no function into one for less.
pub(crate) fn settle(runtime: &Path) -> Result<(), String> {
    let place = |it: std::io::Error| format!("{}: {it}", runtime.display());
    let text = std::fs::read_to_string(runtime).map_err(place)?;
    check_opaque(&text)?;
    std::fs::write(runtime, without_processor(&text)?).map_err(place)
}

/// Refuses a runtime in which LLVM knows an allocator. `clang` ignores the options for that beside some others, and says nothing.
fn check_opaque(text: &str) -> Result<(), String> {
    match ["allockind", "\"alloc-family\""]
        .into_iter()
        .find(|it| text.contains(it))
    {
        None => Ok(()),
        Some(it) => Err(format!(
            "the runtime has `{it}`, with which LLVM could take an allocation that fails as one that worked"
        )),
    }
}

fn without_processor(text: &str) -> Result<String, String> {
    let mut plain = String::new();
    for line in text.lines() {
        let mut line = line.to_string();
        if line.starts_with("attributes #") {
            for name in ["target-cpu", "target-features", "tune-cpu"] {
                let start = format!(" \"{name}\"=\"");
                if let Some((before, rest)) = line.split_once(&start) {
                    let (_, after) = rest.split_once('"').ok_or("an attribute has no end")?;
                    line = format!("{before}{after}");
                }
            }
        }
        plain += &line;
        plain.push('\n');
    }
    Ok(plain)
}

/// Links these to one module in this folder, in which only these names stay public, and optimizes it as a whole. Level 0 only drops
/// what nothing uses.
pub(crate) fn link<'t>(
    parts: &[PathBuf],
    public: impl Iterator<Item = &'t str>,
    level: u32,
    folder: &Path,
    limit: Duration,
) -> Result<PathBuf, String> {
    let (whole, only) = (folder.join("whole.bc"), folder.join("only.bc"));
    // It refuses two public functions of one name.
    run_within(
        Command::new("llvm-link").args(parts).arg("-o").arg(&whole),
        limit,
    )?;
    let passes = match level {
        0 => "internalize,globaldce".to_string(),
        _ => format!("internalize,default<O{level}>,globaldce"),
    };
    let mut opt = tools::passes(&passes, &whole, &only);
    let public: Vec<&str> = public.collect();
    opt.arg(format!("-internalize-public-api-list={}", public.join(",")));
    run_within(&mut opt, limit)?;
    Ok(only)
}

/// Runs LLVM's ThinLTO linker on bitcode modules and emits one relocatable
/// object. The linker performs the cross-module summaries and parallel
/// backend code generation. This is deliberately separate from [`link`],
/// whose full-module optimization is used for a single hosted unit and
/// libraries.
pub(crate) fn thinlto(
    parts: &[PathBuf],
    target: Target,
    jobs: usize,
    level: u32,
    output: &Path,
    limit: Duration,
) -> Result<(), String> {
    if parts.is_empty() {
        return Err("ThinLTO needs at least one bitcode module".into());
    }
    if target.is_apple() || target.is_windows() {
        // ld64.lld does not implement `-r`, and the COFF linker has no
        // relocatable ThinLTO output mode. llvm-lto2 emits the native object
        // directly after resolving all symbols from the input summaries.
        let mut command = Command::new("llvm-lto2");
        command
            .arg("run")
            .arg(format!("-O{level}"))
            .arg(format!("--thinlto-threads={jobs}"));
        for part in parts {
            let symbols = run_within(
                Command::new("llvm-lto2").arg("dump-symtab").arg(part),
                limit,
            )?;
            for line in symbols.lines() {
                let Some((flags, symbol)) = line.split_once(' ') else {
                    continue;
                };
                if flags.starts_with(['D', 'H']) {
                    command
                        .arg("-r")
                        .arg(format!("{},{symbol},px", part.display()));
                }
            }
            command.arg(part);
        }
        let prefix = output.with_extension("lto");
        let generated = prefix.with_extension("lto.0");
        let _ = std::fs::remove_file(&generated);
        run_within(command.arg("-o").arg(&prefix), limit)?;
        std::fs::rename(&generated, output).map_err(|error| {
            format!(
                "{}: llvm-lto2 did not produce {}: {error}",
                output.display(),
                generated.display()
            )
        })?;
        Ok(())
    } else {
        let mut command = Command::new("ld.lld");
        command
            .arg("-r")
            .arg(format!("--thinlto-jobs={jobs}"))
            .arg(format!("--lto-O{level}"))
            .args(parts)
            .arg("-o")
            .arg(output)
            // `llc` emits PIC objects and hosted links are PIE on ELF. Keep
            // the ThinLTO backend on the same relocation model as the
            // independent path.
            .arg("-plugin-opt=-relocation-model=pic");
        run_within(&mut command, limit).map(|_| ())
    }
}

#[cfg(test)]
mod test;
