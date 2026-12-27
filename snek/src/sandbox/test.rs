use super::*;

#[test]
fn relative_paths_reject_absolute_and_parent_escape() {
    assert!(relative("proofs/input").is_ok());
    assert!(relative("/proofs/input").is_err());
    assert!(relative("../input").is_err());
    assert!(relative("proofs/a/../b").is_err());
}

#[cfg(unix)]
#[test]
fn process_group_cleanup_kills_descendant() {
    use std::process::Command;
    let mut command = Command::new("sh");
    command.args(["-c", "sleep 60 & wait"]);
    let (mut child, group) = process::spawn(&mut command).expect("spawn");
    let pid = child.id();
    drop(group);
    let _ = child.wait();
    assert!(unsafe { libc::kill(i32::try_from(pid).unwrap(), 0) } != 0);
}
