//! The process environment and command setup that affect every tester verdict.

#[cfg(target_os = "macos")]
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::Stdio;
use std::process::{Command, ExitStatus};
#[cfg(target_os = "macos")]
use std::sync::mpsc;
#[cfg(target_os = "macos")]
use std::thread;
#[cfg(target_os = "macos")]
use std::time::Duration;

/// What a test program may use, in seconds of CPU. With a mistake in `mir2rs` a loop may never end, and all of them together would
/// keep the host busy until someone looks.
const MOST_CPU: u32 = 200;
#[cfg(target_os = "macos")]
const ASAN_STARTUP_TIMEOUT: Duration = Duration::from_secs(5);

pub type Environment = BTreeMap<OsString, OsString>;

/// This process's own variables, without what `cargo run` adds for the program that it runs, which would tell another Cargo and
/// the tests that they are part of `snek`, and without what has tests take few inputs, which only a target says.
pub fn inherited() -> Environment {
    let is_ours = |name: &OsStr| {
        let name = name.to_string_lossy();
        matches!(
            &*name,
            "CARGO"
                | "CARGO_MANIFEST_DIR"
                | "CARGO_MANIFEST_PATH"
                | "CARGO_PRIMARY_PACKAGE"
                | "RUST_RECURSION_COUNT"
                | "SNEK_SMOKE"
        ) || name.starts_with("CARGO_PKG_")
            || name.starts_with("CARGO_BIN_")
    };
    let mut found: Environment = std::env::vars_os().filter(|it| !is_ours(&it.0)).collect();
    let built = std::env::current_exe().ok();
    let built = built.as_deref().and_then(Path::parent);
    for name in LIBRARIES {
        if let Some(folders) = found.remove(OsStr::new(name))
            && let Some(own) = without_cargos(&folders, built)
        {
            found.insert(name.into(), own);
        }
    }
    // On a Mac, AddressSanitizer looks for leaks only when asked to.
    let mut options = OsString::from("detect_leaks=1");
    if let Some(own) = found.get(OsStr::new("ASAN_OPTIONS")) {
        options.push(":");
        options.push(own);
    }
    found.insert("ASAN_OPTIONS".into(), options);
    found
}

pub const LIBRARIES: [&str; 2] = ["LD_LIBRARY_PATH", "DYLD_FALLBACK_LIBRARY_PATH"];

pub fn without_cargos(folders: &OsStr, built: Option<&Path>) -> Option<OsString> {
    let is_cargos = |it: &PathBuf| {
        built.is_some_and(|built| it.starts_with(built))
            || (it.ends_with("lib") && it.to_string_lossy().contains("/lib/rustlib/"))
    };
    let own: Vec<_> = std::env::split_paths(folders)
        .filter(|it| !it.as_os_str().is_empty() && !is_cargos(it))
        .collect();
    let own = std::env::join_paths(own).ok()?;
    (!own.is_empty()).then_some(own)
}

pub fn which(environment: &Environment, name: &str) -> Option<PathBuf> {
    let folders = environment.get(OsStr::new("PATH"))?;
    let mut programs = std::env::split_paths(folders).map(|it| it.join(name));
    programs.find(|it| {
        use std::os::unix::fs::PermissionsExt;
        it.metadata()
            .is_ok_and(|it| it.is_file() && it.permissions().mode() & 0o111 != 0)
    })
}

/// A command with only these variables.
pub fn command(
    environment: &Environment,
    name: &OsStr,
    more: &BTreeMap<String, String>,
) -> Command {
    let found = name
        .to_str()
        .filter(|it| !it.contains('/'))
        .and_then(|it| which(environment, it));
    let mut command = Command::new(found.as_deref().map_or(name, Path::as_os_str));
    command.env_clear().envs(environment).envs(more);
    command
}

/// Check that the host's C AddressSanitizer runtime can start before building a target that relies on it.
///
/// Rust's sanitizer runtime is separate from clang's. A Darwin clang runtime can stall before `main`, so the tester's CPU limit
/// cannot catch it. Keep this as a diagnostic guard: a broken runtime is an error, never a reason to skip ASan.
#[cfg(target_os = "macos")]
pub fn probe_asan(environment: &Environment) -> Result<()> {
    use crate::unix::{Signal, kill_process_group};
    use std::os::unix::process::CommandExt;

    let compiler =
        which(environment, "clang").context("ASan startup probe needs `clang` on PATH")?;
    let folder = tempfile::tempdir().context("ASan startup probe can't make a temporary folder")?;
    let source = folder.path().join("main.c");
    let binary = folder.path().join("main");
    std::fs::write(&source, "int main(void) { return 0; }\n")
        .context("ASan startup probe can't write its C source")?;

    let mut build = command(environment, OsStr::new("clang"), &BTreeMap::new());
    let built = build
        .args(["-O0", "-fsanitize=address"])
        .arg(&source)
        .args(["-o"])
        .arg(&binary)
        .output()
        .context("ASan startup probe can't run clang")?;
    ensure!(
        built.status.success(),
        "ASan startup probe couldn't compile with {}:\n{}",
        compiler.display(),
        String::from_utf8_lossy(&built.stderr).trim()
    );

    let diagnostic = |program: &str, args: &[&str]| -> Result<String> {
        let output = command(environment, OsStr::new(program), &BTreeMap::new())
            .args(args)
            .output()
            .with_context(|| format!("ASan startup probe can't inspect `{program}`"))?;
        Ok(format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ))
    };
    let compiler_version = diagnostic("clang", &["--version"])?;
    let runtime = diagnostic(
        "otool",
        &["-L", binary.to_str().context("probe path isn't UTF-8")?],
    )?;
    let shell = diagnostic("sh", &["-c", "printf 'shell=%s\\n' \"$0\"; command -v sh"])?;

    let mut run = command(environment, binary.as_os_str(), &BTreeMap::new());
    run.stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let child = run
        .spawn()
        .context("ASan startup probe can't start its binary")?;
    let pid = i32::try_from(child.id()).context("ASan startup probe PID doesn't fit in i32")?;
    let (sender, receiver) = mpsc::sync_channel(1);
    thread::spawn(move || sender.send(child.wait_with_output()));
    let result = match receiver.recv_timeout(ASAN_STARTUP_TIMEOUT) {
        Ok(result) => result.context("ASan startup probe couldn't wait for its binary")?,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            kill_process_group(pid, Signal::KILL)
                .context("ASan startup probe couldn't stop its hung binary")?;
            let _ = receiver.recv();
            anyhow::bail!(
                "ASan startup probe timed out after {}s before `main`\ncompiler: {}\ncompiler version:\n{}\nruntime:\n{}\nshell:\n{}",
                ASAN_STARTUP_TIMEOUT.as_secs(),
                compiler.display(),
                compiler_version.trim(),
                runtime.trim(),
                shell.trim()
            );
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            anyhow::bail!("ASan startup probe waiter stopped unexpectedly")
        }
    };
    ensure!(
        result.status.success(),
        "ASan startup probe exited unsuccessfully ({})\ncompiler: {}\ncompiler version:\n{}\nruntime:\n{}\nshell:\n{}\nstdout:\n{}\nstderr:\n{}",
        result.status,
        compiler.display(),
        compiler_version.trim(),
        runtime.trim(),
        shell.trim(),
        String::from_utf8_lossy(&result.stdout).trim(),
        String::from_utf8_lossy(&result.stderr).trim()
    );
    println!(
        "ASan startup probe passed\ncompiler: {}\ncompiler version:\n{}\nruntime:\n{}\nshell:\n{}",
        compiler.display(),
        compiler_version.trim(),
        runtime.trim(),
        shell.trim()
    );
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn probe_asan(_environment: &Environment) -> anyhow::Result<()> {
    Ok(())
}

/// The command that runs this program with a limit on the CPU time of each of its processes.
pub fn limited(
    environment: &Environment,
    program: impl AsRef<OsStr>,
    more: &BTreeMap<String, String>,
) -> Command {
    let mut command = command(environment, OsStr::new("sh"), more);
    // Only the soft limit, as the hard one sends SIGKILL, which is also what a host without memory does.
    let script = format!("ulimit -S -t {MOST_CPU} && exec \"$@\"");
    command.args(["-c", &script, "sh"]).arg(program);
    command
}

/// How Cargo reports a process that ended by a signal.
pub fn number(status: ExitStatus) -> i32 {
    let signal = || status.signal().unwrap_or(1).saturating_neg();
    status.code().unwrap_or_else(signal)
}

pub fn of_signal(status: i32) -> String {
    let status = ExitStatus::from_raw(status.saturating_neg());
    let mut text = format!(
        "\n{}\n",
        status.to_string().replace(" (", ", ").replace(')', "")
    );
    if status.signal() == Some(crate::unix::Signal::XCPU.as_raw()) {
        text.push_str(&format!(
            "It used {MOST_CPU} seconds of CPU, so one of its loops may never end\n"
        ));
    }
    text
}
