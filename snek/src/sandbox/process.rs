//! Own each process group until its leader exits. Drain pipes after killing descendants.
#[cfg(target_os = "linux")]
use crate::unix::kill_process_tree;
#[cfg(unix)]
use crate::unix::{Signal, kill_process_group};
use anyhow::{Context, Result};
use std::{
    collections::BTreeSet,
    io::{self, Read},
    process::{Child, Command, Output, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    sync::{Mutex, OnceLock, PoisonError},
    thread,
};

// The normal worker gives each child its own process group. A native runner
// already owns the group, so its children are tracked by PID instead.
static ACTIVE: Mutex<BTreeSet<(i32, bool)>> = Mutex::new(BTreeSet::new());
static INHERIT_GROUP: AtomicBool = AtomicBool::new(false);

/// Native `snek_runner` already put this worker in the runner's process group.
/// Keeping that group lets interruption reach Cargo and rustc descendants.
pub fn inherit_process_group() {
    INHERIT_GROUP.store(true, Ordering::Release);
}

#[cfg(unix)]
fn inherited_process_group() -> bool {
    #[cfg(target_os = "linux")]
    {
        INHERIT_GROUP.load(Ordering::Acquire)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[cfg(unix)]
fn watch() -> Result<()> {
    static WATCH: OnceLock<io::Result<()>> = OnceLock::new();
    WATCH
        .get_or_init(|| {
            let mut signals =
                signal_hook::iterator::Signals::new(signal_hook::consts::TERM_SIGNALS)?;
            thread::spawn(move || {
                if let Some(signal) = signals.forever().next() {
                    let groups = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
                    for &(id, inherited) in groups.iter() {
                        let _ = if inherited {
                            kill_inherited(id)
                        } else {
                            kill_process_group(id, Signal::KILL)
                        };
                    }
                    std::process::exit(128_i32.saturating_add(signal));
                }
            });
            Ok(())
        })
        .as_ref()
        .copied()
        .map_err(|e| anyhow::anyhow!("{e}"))
}

pub struct Group {
    id: i32,
    inherited: bool,
}
impl Drop for Group {
    fn drop(&mut self) {
        let mut groups = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
        #[cfg(unix)]
        let _ = if self.inherited {
            // The native runner owns the inherited group. Killing it here
            // would also kill the worker and runner, so stop this child's
            // entire tree instead.
            kill_inherited(self.id)
        } else {
            kill_process_group(self.id, Signal::KILL)
        };
        groups.remove(&(self.id, self.inherited));
    }
}

#[cfg(unix)]
fn kill_inherited(pid: i32) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        kill_process_tree(pid, Signal::KILL)
    }
    #[cfg(not(target_os = "linux"))]
    {
        crate::unix::kill_process(pid, Signal::KILL)
    }
}

#[cfg(target_os = "linux")]
pub fn follow(parent: u32) -> io::Result<()> {
    // SAFETY: integer-only syscalls. Compare the parent after prctl to close the fork race.
    unsafe {
        if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
            return Err(io::Error::last_os_error());
        }
        if libc::getppid() as u32 != parent {
            libc::_exit(1);
        }
    }
    Ok(())
}

pub fn spawn(cmd: &mut Command) -> Result<(Child, Group)> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        watch()?;
        let inherited = inherited_process_group();
        if !inherited {
            cmd.process_group(0);
        }
        {
            #[cfg(target_os = "linux")]
            let parent = std::process::id();
            // SAFETY: follow uses no locks or allocation after fork.
            unsafe {
                cmd.pre_exec(move || {
                    #[cfg(target_os = "linux")]
                    follow(parent)?;
                    crate::unix::leave_no_cores()
                });
            }
        }
    }
    let mut groups = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
    let child = cmd
        .spawn()
        .with_context(|| format!("can't start {:?}", cmd.get_program()))?;
    let id = i32::try_from(child.id())?;
    #[cfg(unix)]
    let inherited = inherited_process_group();
    #[cfg(not(unix))]
    let inherited = false;
    groups.insert((id, inherited));
    Ok((child, Group { id, inherited }))
}

pub fn output(cmd: &mut Command) -> Result<Output> {
    capture(cmd, None)
}

/// Preserve the pinned harness's per-test deadline (bazel/run_tests.sh).
pub fn test_output(cmd: &mut Command) -> Result<Output> {
    capture(cmd, Some(std::time::Duration::from_secs(60)))
}

#[cfg(test)]
pub(super) fn test_output_with_limit(
    cmd: &mut Command,
    limit: std::time::Duration,
) -> Result<Output> {
    capture(cmd, Some(limit))
}

fn capture(cmd: &mut Command, limit: Option<std::time::Duration>) -> Result<Output> {
    let (mut child, group) = spawn(cmd.stdout(Stdio::piped()).stderr(Stdio::piped()))?;
    let mut out = child.stdout.take().context("no stdout")?;
    let mut err = child.stderr.take().context("no stderr")?;
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let status = thread::scope(|scope| {
        let a = scope.spawn(|| out.read_to_end(&mut stdout));
        let b = scope.spawn(|| err.read_to_end(&mut stderr));
        let result = if let Some(limit) = limit {
            let (send, receive) = std::sync::mpsc::channel();
            scope.spawn(move || {
                let _ = send.send(child.wait());
            });
            match receive.recv_timeout(limit) {
                Ok(status) => status,
                Err(_) => {
                    // Dropping the guard below kills the child. It also kills
                    // descendants for an owned group or the inherited command
                    // tree. Keep a status so callers can report which test
                    // timed out.
                    #[cfg(unix)]
                    {
                        use std::os::unix::process::ExitStatusExt;
                        Ok(std::process::ExitStatus::from_raw(124 << 8))
                    }
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::ExitStatusExt;
                        Ok(std::process::ExitStatus::from_raw(124))
                    }
                }
            }
        } else {
            child.wait()
        };
        drop(group);
        a.join().map_err(|_| anyhow::anyhow!("reading stdout"))??;
        b.join().map_err(|_| anyhow::anyhow!("reading stderr"))??;
        anyhow::Ok(result?)
    })?;
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}
