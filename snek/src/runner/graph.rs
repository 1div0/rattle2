//! Experimental client. Only digests and physical file placement cross back to the store.
use super::*;
use crate::{Host, repo::Reader, report::Line};
use snek::explain::StepRecord;
use snek::ledger::Target;

pub(super) fn request(
    host: &Host,
    crates: &[Crate],
    action: Action,
    only: Option<&[String]>,
) -> Message {
    let mut out = Message::default();
    out.text("graph");
    out.text(action.word());
    out.0.push(if action == Action::Status { 2 } else { 0 });
    out.digest(host.toolchain.compiler);
    out.number(drive::BUDGET);
    out.path(&host.repo.root);
    out.path(host.store.scratch());
    out.path(&host.store.steps());
    out.text("");
    out.number(crates.len());
    for one in crates {
        out.text(&one.folder);
        out.texts(&one.below);
    }
    out.maybe(only, |out, only| out.texts(only));
    for one in crates {
        out.flag(one.is_foreign);
        out.number(one.files.len());
        for (path, digest) in &one.files {
            out.text(path);
            out.digest(*digest);
            out.flag(one.of_program.contains(path));
        }
    }
    out
}

fn step(it: &mut Answer) -> Result<StepRecord> {
    Ok(StepRecord {
        name: it.text()?,
        toolchain: it.digest()?,
        command: it.digest()?,
        key: it.digest()?,
        inputs: it.outputs()?,
        has_failed: it.flag()?,
        why: match it.byte()? {
            0 => Why::Reused,
            1 => Why::New,
            2 => Why::Changed {
                inputs: it.list(Answer::text)?,
            },
            3 => Why::Damaged { reason: it.text()? },
            4 => Why::Absent,
            5 => Why::Asked,
            6 => Why::Trial,
            tag => bail!("unknown reason {tag}"),
        },
    })
}

pub(super) fn run(
    host: &Host,
    crates: &[Crate],
    action: Action,
    request: Message,
) -> Result<(Vec<Verdict>, Vec<Option<Vec<StepRecord>>>)> {
    let program = host.runner.as_ref().context("graph needs the runner")?;
    let folders = BTreeMap::new();
    let runner = Runner {
        program,
        action,
        crates: host.crates(),
        store: &host.store,
        sandbox: &host.sandbox,
        folders: &folders,
    };
    let mut child = program.take()?;
    let to = child.child.stdin.as_mut().context("stdin")?;
    let from = child.child.stdout.as_mut().context("stdout")?;
    write(to, &request)?;
    let (tag, mut answer) = receive(from)?;
    ensure!(
        tag == TOOLCHAIN && answer.digest()? == host.toolchain.sandbox,
        "wrong toolchain"
    );
    let look = action == Action::Status;
    let trust = if look { Trust::Stamps } else { Trust::Bytes };
    let claims = if action == Action::Check {
        &crates[crates.len() - 1..]
    } else {
        crates
    };
    loop {
        let (tag, mut it) = receive(from)?;
        match tag {
            LOOK => write(to, &runner.look(it.number()?, it.digest()?, trust))?,
            WANT if !look => {
                let mut out = Message::tagged(WANT);
                out.number(it.number()?);
                for digest in it.list(Answer::digest)? {
                    host.store.file(digest)?;
                }
                out.text("");
                out.text(""); // A trial starts with a fresh cache in this experiment.
                write(to, &out)?;
            }
            MADE if !look => {
                let mut out = Message::tagged(MADE);
                out.number(it.number()?);
                let (keep, key) = (it.flag()?, it.digest()?);
                let mut made = Vec::new();
                for (digest, path) in it.list(|it| Ok((it.digest()?, it.text()?)))? {
                    let path = TempPath::try_from_path(path)?;
                    host.store
                        .add(digest, NamedTempFile::from_parts(File::open(&path)?, path))?;
                    made.push(digest);
                }
                let kept = it.text()?;
                if !kept.is_empty() {
                    std::fs::remove_file(kept)?;
                }
                if keep {
                    host.store.pack(key, &made)?;
                }
                out.text("");
                write(to, &out)?;
            }
            FOUND => {}
            ENDED if !look => {
                let (_id, _key, how, _outputs, _status) = (
                    it.number()?,
                    it.digest()?,
                    it.byte()?,
                    it.outputs()?,
                    it.byte()?,
                );
                let text = it.bytes()?;
                ensure!(how != 2, "{}", String::from_utf8_lossy(&text));
                if how != 0 {
                    eprintln!("{}", String::from_utf8_lossy(&text));
                }
            }
            RECORDS => {
                let mut out = Message::default();
                let open = it.list(Answer::flag)?;
                ensure!(open.len() == claims.len(), "wrong record count");
                out.number(open.len());
                for (needed, one) in open.into_iter().zip(claims) {
                    let target = if action == Action::Check {
                        Target::Trial
                    } else {
                        Target::Mir
                    };
                    let record = if needed {
                        host.repo.record(&one.folder, target)?
                    } else {
                        None
                    };
                    out.maybe(record.as_ref(), write_record);
                }
                write(to, &out)?;
            }
            VERDICTS => {
                let records = if look {
                    Vec::new()
                } else {
                    it.list(|it| it.maybe(|it| it.list(step)))?
                };
                let verdicts = Verdicts::read(&mut it, Action::Status)?.0;
                ensure!(
                    it.0.position() == it.0.get_ref().len() as u64,
                    "trailing reply"
                );
                ensure!(
                    verdicts.len() == claims.len() && (look || records.len() == claims.len()),
                    "wrong claim count"
                );
                let status = child.child.wait()?;
                child.group.reaped();
                ensure!(
                    status.success() && !verdicts.contains(&Verdict::Wrong),
                    "invalid graph"
                );
                return Ok((verdicts, records));
            }
            tag => bail!("unexpected event {tag}"),
        }
    }
}

// Match the scale.py fixture exactly. Refuse other queries instead of fabricating output.
pub(crate) fn scale(host: &Host) -> Result<Vec<Line>> {
    let chains = host.all()?;
    let reader = Reader::Look(&host.seen);
    let mut known = host.crates().read_all(&chains, reader)?;
    let mut graph = Vec::new();
    let mut ids = HashMap::new();
    let mut wanted = Vec::new();
    for chain in chains {
        ensure!(host.declared(&chain).is_none(), "foreign image");
        for one in host.crates().read(&chain, &mut known, reader)? {
            ensure!(!one.files.contains_key("src/main.rt"), "only libraries");
            if !ids.contains_key(&one.folder) {
                ids.insert(one.folder.clone(), graph.len());
                graph.push(one);
            }
        }
        let last = chain.folders.last().context("empty chain")?;
        wanted.push(ids[&known[last].folder]);
    }
    let request = request(host, &graph, Action::Status, None);
    let (results, _) = run(host, &graph, Action::Status, request)?;
    host.seen.save(|_| true)?;
    wanted
        .into_iter()
        .map(|i| {
            ensure!(results[i] == Verdict::Unknown, "expected a cache miss");
            Ok(Line::new(
                graph[i].folder.clone(),
                Some(Target::Mir),
                Ok(Standing::Unknown),
            ))
        })
        .collect()
}
