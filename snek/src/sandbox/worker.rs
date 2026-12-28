use super::*;
use anyhow::{Context, Result, ensure};
use std::io::Write;
#[cfg(unix)]
use std::os::fd::FromRawFd;
use std::path::PathBuf;

/// The native runner is a process group leader. process.c passes the step
/// over stdin so only the worker's fixed name appears in the argument list.
pub(crate) fn main() -> Result<u8> {
    use std::io::Read;
    #[cfg(target_os = "linux")]
    // SAFETY: getpgrp has no arguments or preconditions. If our parent
    // already died, the inherited group still identifies it.
    process::follow(unsafe { libc::getpgrp() } as u32)?;
    process::inherit_process_group();
    let mut request = String::new();
    std::io::stdin().read_to_string(&mut request)?;
    let mut args = request
        .strip_suffix('\0')
        .context("truncated step")?
        .split('\0')
        .map(String::from);
    let stdlib = PathBuf::from(args.next().context("missing stdlib")?);
    let checkout = PathBuf::from(args.next().context("missing checkout")?);
    let commit = args.next().context("missing commit")?;
    let image = match args.next().context("missing image")?.as_str() {
        "-" => None,
        it => Some(it.to_owned()),
    };
    let has_checkout = args.next().context("missing checkout flag")? == "1";
    let kept = match args.next().context("missing kept")?.as_str() {
        "" | "-" => None,
        it => Some(it.to_owned()),
    };
    let before = match args.next().context("missing trial cache")?.as_str() {
        "" | "-" => None,
        it => Some(PathBuf::from(it)),
    };
    let output_count: usize = args.next().context("missing output count")?.parse()?;
    let outputs = (0..output_count)
        .map(|_| args.next().context("missing output"))
        .collect::<Result<Vec<_>>>()?;
    let input_count: usize = args.next().context("missing input count")?.parse()?;
    let mut files = Vec::with_capacity(input_count);
    for _ in 0..input_count {
        let from = PathBuf::from(args.next().context("missing input source")?);
        let name = args.next().context("missing input name")?;
        files.push((name, from));
    }
    ensure!(
        args.next().as_deref() == Some("--"),
        "missing step command separator"
    );
    let command = args.collect::<Vec<_>>();
    let work_root = stdlib
        .ancestors()
        .nth(3)
        .context("missing toolchain cache")?
        .join("work");
    let sealed = Sealed {
        stdlib,
        checkout,
        commit,
        work_root,
        code: CODE,
    };
    #[cfg(unix)]
    let cores = if command.first().is_some_and(|op| op == "answers") {
        // SAFETY: duplicate the pipe supplied by process.c, take ownership
        // only of the new descriptor and never lend it to subprocesses.
        let fd = unsafe { libc::fcntl(5, libc::F_DUPFD_CLOEXEC, 0) };
        if fd < 0 {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: fcntl returned a new owned file descriptor above.
        Some(unsafe { File::from_raw_fd(fd) })
    } else {
        None
    };
    #[cfg(not(unix))]
    let cores = None;
    let work = sealed.stage(
        files
            .iter()
            .map(|(name, path)| (name.as_str(), path.clone()))
            .collect(),
        image.as_deref(),
        has_checkout,
    )?;
    let done = work.run(
        &command,
        &outputs,
        kept.as_deref(),
        before.as_deref(),
        image.as_deref(),
        cores.as_ref(),
    )?;
    eprint!("{}", done.text);
    let mut stdout = std::io::BufWriter::new(std::io::stdout().lock());
    writeln!(stdout, "status {}", done.status)?;
    if let Some(archive) = done.kept {
        let name = kept.as_deref().context("kept name missing")?;
        send(&mut stdout, archive.reopen()?, name)?;
    }
    if done.status == 0 {
        for name in &outputs {
            send(&mut stdout, work.output(name)?, name)?;
        }
    }
    writeln!(stdout, "end")?;
    stdout.flush()?;
    Ok(0)
}

fn send(out: &mut impl Write, mut file: File, name: &str) -> Result<()> {
    writeln!(out, "{} {name}", file.metadata()?.len())?;
    io::copy(&mut file, out)?;
    Ok(())
}
