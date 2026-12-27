//! Keep cases in input order even when chunks finish out of order.
use super::*;
pub(super) fn answers(
    work: &Work<'_>,
    args: &[String],
    outputs: &[String],
    pipe: &File,
    text: &mut String,
) -> Result<u8> {
    let ([_, slice, function], [output]) = (args, outputs) else {
        bail!("invalid interpreter command")
    };
    let mut file = File::create(work.path(destination(output)?))?;
    let run = |input: Option<PathBuf>| {
        crate::cores::using(pipe, || {
            let mut cmd = work.executable("proofs/interpret")?;
            cmd.args([slice, function]);
            if let Some(input) = input {
                cmd.arg("1").stdin(File::open(input)?);
            }
            process::output(&mut cmd)
        })
    };
    let cases = work.path("proofs/cases.txt");
    let results = if cases.exists() {
        let data = fs::read(cases)?;
        if data.is_empty() {
            return Ok(0);
        }
        let lines = data.split_inclusive(|b| *b == b'\n').collect::<Vec<_>>();
        thread::scope(|scope| {
            let mut jobs = Vec::new();
            for (i, chunk) in lines.chunks(lines.len().div_ceil(32)).enumerate() {
                let path = work.path(format!("tmp/part.{i}"));
                fs::write(&path, chunk.concat())?;
                jobs.push(scope.spawn(move || run(Some(path))));
            }
            jobs.into_iter()
                .map(|job| {
                    job.join()
                        .map_err(|_| anyhow::anyhow!("interpreter thread panicked"))?
                })
                .collect::<Result<Vec<_>>>()
        })?
    } else {
        vec![run(None)?]
    };
    for result in results {
        if !result.status.success() {
            return finish(result, text);
        }
        file.write_all(&result.stdout)?;
    }
    Ok(0)
}
