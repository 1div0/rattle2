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
        thread::scope(|scope| {
            let mut jobs = Vec::new();
            for (i, chunk) in split_cases(&data).into_iter().enumerate() {
                let path = work.path(format!("tmp/part.{i}"));
                fs::write(&path, chunk)?;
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

/// Split interpreter input into at most 32 non-empty jobs without ever asking
/// `chunks` for a zero width. A final unterminated line stays in its chunk.
fn split_cases(data: &[u8]) -> Vec<Vec<u8>> {
    let lines = data
        .split_inclusive(|byte| *byte == b'\n')
        .collect::<Vec<_>>();
    if lines.is_empty() {
        return Vec::new();
    }
    let width = lines.len().div_ceil(32);
    lines.chunks(width).map(|chunk| chunk.concat()).collect()
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::cores::using;
    use std::sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering},
    };
    use std::time::Duration;

    #[test]
    fn short_and_empty_cases_are_split_safely() {
        for input in [
            b"".as_slice(),
            b"00\n",
            b"1f\n7e\n00121c0e10\n",
            b"1f\n7e\n00121c0e10",
        ] {
            let chunks = split_cases(input);
            assert_eq!(chunks.concat(), input);
            assert!(chunks.len() <= 32);
        }
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_interpreters_share_core_slots() {
        let cores = Cores::new(1).unwrap();
        let barrier = Arc::new(Barrier::new(2));
        let active = Arc::new(AtomicUsize::new(0));
        let maximum = Arc::new(AtomicUsize::new(0));
        thread::scope(|scope| {
            for _ in 0..2 {
                let (barrier, active, maximum) = (barrier.clone(), active.clone(), maximum.clone());
                let pipe = cores.pipe.try_clone().unwrap();
                scope.spawn(move || {
                    barrier.wait();
                    using(&pipe, || {
                        let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                        maximum.fetch_max(now, Ordering::SeqCst);
                        thread::sleep(Duration::from_millis(5));
                        active.fetch_sub(1, Ordering::SeqCst);
                        Ok::<_, anyhow::Error>(())
                    })
                    .unwrap();
                });
            }
        });
        assert_eq!(maximum.load(Ordering::SeqCst), 1);
    }
}
