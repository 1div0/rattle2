use super::*;
use anyhow::{Context, Result, ensure};
use std::io::Write;
use std::path::PathBuf;

/// Private worker used by the native Rattle runner. Its arguments are internal and never enter a plan key.
pub(crate) fn main(mut args: impl Iterator<Item = String>) -> Result<u8> {
    let _ = args.next();
    let _ = args.next();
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
    let kept_name = kept.clone();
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
    let work_root = std::env::temp_dir().join("rattle2").join("snek-worker");
    fs::create_dir_all(&work_root)?;
    sweep_stale(&work_root)?;
    let sealed = Sealed {
        stdlib,
        checkout,
        commit,
        work_root,
    };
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
        None,
    )?;
    eprint!("{}", done.text);
    let mut stdout = std::io::BufWriter::new(std::io::stdout().lock());
    writeln!(stdout, "status {}", done.status)?;
    if let Some(kept) = done.kept {
        let bytes = std::fs::read(kept.path())?;
        let name = kept_name.as_deref().context("kept name missing")?;
        writeln!(stdout, "{} {}", bytes.len(), name)?;
        stdout.write_all(&bytes)?;
        let _ = std::fs::remove_file(kept.path());
    }
    if done.status == 0 {
        for name in &outputs {
            let mut file = work.output(name)?;
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut file, &mut bytes)?;
            writeln!(stdout, "{} {}", bytes.len(), name)?;
            stdout.write_all(&bytes)?;
        }
    }
    writeln!(stdout, "end")?;
    stdout.flush()?;
    Ok(0)
}
