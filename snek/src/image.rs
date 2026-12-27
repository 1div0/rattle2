//! Link only the declared sources and the imported symbols staged with them.
use crate::sandbox::{Work, finish, process, relative};
use anyhow::{Context, Result, ensure};
use std::path::PathBuf;

#[cfg(test)]
mod test;

pub fn place(program: &str, path: &str) -> Result<PathBuf> {
    relative(program)?;
    relative(path)?;
    Ok(match path.strip_prefix("proofs/") {
        Some(name) => PathBuf::from(format!(".tmp/proofs/{program}.foreign")).join(relative(name)?),
        None => PathBuf::from("tests/image").join(relative(path)?),
    })
}

pub fn link(work: &Work<'_>, program: &str, script: &str, text: &mut String) -> Result<u8> {
    relative(script)?;
    ensure!(
        work.path(script).is_file(),
        "missing image script for {program}"
    );
    let mut cmd = work.command("/bin/sh");
    cmd.args([script, "tmp/image"])
        .env("CARGO_NET_OFFLINE", "true");
    for name in [
        "PATH",
        "LIBURING_INCLUDE",
        "LIBURING_LIB",
        "RUSTUP_HOME",
        "CARGO_HOME",
    ] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    let code = finish(process::output(&mut cmd)?, text)?;
    if code == 0 {
        let file = work
            .path("tmp/image")
            .symlink_metadata()
            .context("the script deleted the image")?;
        ensure!(file.is_file() && file.len() > 0, "{script} wrote no image");
    }
    Ok(code)
}
