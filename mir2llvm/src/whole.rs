//! Links modules and the runtime to one, so that LLVM sees into every call between them before it makes the code.
//!
//! Then it could also see that nothing needs a block of memory, and take the allocation as one that worked. `fallible_allocations` lets
//! a program count on the error of a size that no system has, so LLVM may not know C's allocator as such: see [`OPAQUE`].

use crate::tools::{self, Image, run_within, save};
use crate::{Options, RUNTIME};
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

#[cfg(test)]
mod test;
