//! Walk the pinned bootstrap BUILD files in dependency order, as bootstrap/steps.sh does.
use super::*;
use std::collections::BTreeSet;

fn name(label: &str) -> &str {
    label.rsplit(['/', ':']).next().unwrap_or(label)
}
fn visit(
    work: &Work<'_>,
    label: &str,
    marks: bool,
    seen: &mut BTreeSet<String>,
    words: &mut Vec<String>,
) -> Result<()> {
    if !seen.insert(label.to_owned()) {
        return Ok(());
    }
    let folder = label.split(':').next().context("missing label")?;
    let base = format!("rattle/rattle/{folder}");
    let build = fs::read_to_string(work.path(format!("{base}/BUILD.bazel")))
        .with_context(|| format!("missing BUILD.bazel for {label}"))?;
    let mut deps = Vec::new();
    if label != "library/core" {
        deps.push("library/core");
    }
    for line in build.lines() {
        let line = line.trim_start();
        let line = line.strip_prefix("deps = [").unwrap_or(line);
        if let Some(label) = line.strip_prefix("\"//") {
            deps.push(label.split_once('"').context("malformed dependency")?.0);
        }
    }
    for dep in &deps {
        visit(work, dep, marks, seen, words)?;
    }
    let krate = name(label);
    let root = match krate {
        "table_listings" => "stdlib/listings.rt".to_owned(),
        "lower" if marks => marks::lower(work)?,
        _ => ["lib", "main"]
            .map(|it| format!("{base}/src/{it}.rt"))
            .into_iter()
            .find(|path| work.path(path).is_file())
            .with_context(|| format!("missing source for {label}"))?,
    };
    let rest = std::iter::once(root.as_str())
        .chain(deps.into_iter().map(name))
        .collect::<Vec<_>>();
    words.push(format!("{krate}={}", rest.join(",")));
    Ok(())
}
pub(super) fn build(work: &Work<'_>, tool: &str, text: &mut String) -> Result<u8> {
    let labels = &[
        "compiler/backend/codegen",
        "compiler/backend/object",
        "compiler/base",
        "compiler/encoding",
        "compiler/interpreter",
        "compiler/limits",
        "compiler/mir",
        "compiler/resolve",
        "compiler/syntax",
        "compiler/types",
        "compiler/backend/bodies:mir_library",
        "compiler/cli/header:file_header",
    ];
    let marks = tool == "lines";
    let roots: &[&str] = if marks { &["compiler/driver"] } else { labels };
    let mut words = Vec::new();
    let mut seen = BTreeSet::new();
    for &root in roots.iter().chain(["library/std"].iter()) {
        visit(work, root, marks, &mut seen, &mut words)?;
    }
    let uses = if marks {
        marks::USES.to_owned()
    } else {
        labels
            .iter()
            .map(|label| name(label))
            .collect::<Vec<_>>()
            .join(",")
    };
    let folder = if tool == "join" { "corpus/join" } else { tool };
    words.push(format!("{tool}=ours/{folder}/src/main.rt,core,std,{uses}"));
    let mut cmd = work.command("stdlib/rattle");
    cmd.args([
        "build",
        "--output",
        &format!("tmp/{tool}"),
        "--unproved",
        "-O3",
        "--crate-name",
        tool,
        "--library-crates",
        "core,os,access,heap,global,alloc,std",
    ])
    .args(words);
    finish(process::output(&mut cmd)?, text)
}
