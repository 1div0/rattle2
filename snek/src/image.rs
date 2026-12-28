//! Link only the declared sources and the imported symbols staged with them.
use crate::sandbox::{Work, finish, process, relative};
use anyhow::{Context, Result, ensure};
use std::path::PathBuf;

#[cfg(test)]
mod test;

pub fn place(program: &str, path: &str) -> Result<PathBuf> {
    relative(program)?;
    relative(path)?;
    Ok(
        match path
            .strip_prefix("proofs/")
            .filter(|name| PathBuf::from(name).components().count() == 1)
        {
            Some(name) => PathBuf::from(format!("tests/image/.tmp/proofs/{program}.foreign"))
                .join(relative(name)?),
            None => PathBuf::from("tests/image").join(relative(path)?),
        },
    )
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
    if let Some(path) = std::env::var_os("PATH") {
        cmd.env("PATH", path);
    }
    // `Work::command` clears the environment and the staged image scripts
    // replace HOME with their private directory before invoking Cargo. Pass
    // Cargo's host cache explicitly so offline vendoring can resolve the
    // declared lockfile without giving the script the host HOME.
    let cargo_home = std::env::var_os("CARGO_HOME")
        .or_else(|| std::env::home_dir().map(|home| home.join(".cargo").into_os_string()));
    if let Some(value) = cargo_home {
        cmd.env("CARGO_HOME", value);
    }
    // The sandbox starts with a cleared environment. Pass only values needed
    // by the generic image toolchain, including proxy and TLS configuration.
    for name in [
        "CARGO_HOME",
        "RUSTUP_HOME",
        "LIBURING_INCLUDE",
        "LIBURING_LIB",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "CARGO_NET_GIT_FETCH_WITH_CLI",
    ] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    let output = process::output(&mut cmd)?;
    let mut messages = String::new();
    let code = finish(output, &mut messages)?;
    text.push_str(&messages.replace(work.path("").to_string_lossy().trim_end_matches('/'), "."));
    if code == 0 {
        let file = work
            .path("tmp/image")
            .symlink_metadata()
            .context("the script deleted the image")?;
        ensure!(file.is_file() && file.len() > 0, "{script} wrote no image");
    }
    Ok(code)
}
