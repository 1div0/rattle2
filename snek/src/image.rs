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
        if std::env::var_os("RUSTUP_HOME").is_none()
            && let Some(home) = std::env::var_os("HOME")
        {
            cmd.env("RUSTUP_HOME", PathBuf::from(home).join(".rustup"));
        }
        // Resolve the lockfile and registry before the actual link runs
        // offline. This is the only foreign-image phase allowed network.
        let mut fetch = work.command("cargo");
        fetch.env_remove("CARGO_NET_OFFLINE").args([
            "fetch",
            "--locked",
            "--manifest-path",
            "tests/image/native/image/Cargo.toml",
        ]);
        for name in [
            "PATH",
            "CARGO_HOME",
            "LIBURING_INCLUDE",
            "LIBURING_LIB",
            "RUSTUP_HOME",
        ] {
            if let Some((_, Some(value))) = cmd.get_envs().find(|(key, _)| *key == name) {
                fetch.env(name, value);
            }
        }
        let fetched = process::output(&mut fetch)?;
        let mut fetched_text = String::new();
        let fetched_code = finish(fetched, &mut fetched_text)?;
        text.push_str(&fetched_text);
        if fetched_code != 0 {
            return Ok(fetched_code);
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
