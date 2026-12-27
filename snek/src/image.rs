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
        Some(name) => PathBuf::from(format!("tests/image/.tmp/proofs/{program}.foreign"))
            .join(relative(name)?),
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
    if let Some(path) = std::env::var_os("PATH") {
        cmd.env("PATH", path);
    }
    if program == "native_ffi" {
        // Cargo vendor reads the local registry before the script switches
        // CARGO_HOME to its private, vendored configuration.
        let cargo_home = std::env::var_os("CARGO_HOME")
            .or_else(|| std::env::home_dir().map(|home| home.join(".cargo").into_os_string()));
        if let Some(value) = cargo_home {
            cmd.env("CARGO_HOME", value);
        }
        for name in ["LIBURING_INCLUDE", "LIBURING_LIB", "RUSTUP_HOME"] {
            if let Some(value) = std::env::var_os(name) {
                cmd.env(name, value);
            }
        }
        // mbx may expose its C compiler as a relative path. The step's
        // current directory is private, so resolve tool paths before clearing
        // the environment rather than leaking that private directory to Cargo.
        for name in ["CC", "HOST_CC", "AR", "HOST_AR", "RANLIB", "HOST_RANLIB"] {
            if let Some(value) = std::env::var_os(name) {
                let path = PathBuf::from(&value);
                cmd.env(
                    name,
                    if path.is_relative() {
                        std::env::current_dir()?.join(path)
                    } else {
                        path
                    },
                );
            }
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
