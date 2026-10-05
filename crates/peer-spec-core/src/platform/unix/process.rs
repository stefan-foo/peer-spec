//! Process groups, the child's signal mask and exit status.
use std::io;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, ExitStatus};

/// Starts the command in a new process group whose ID is the child's PID, so
/// [`kill_process_group`] reaches the child and every descendant that stays in the group.
pub(crate) fn own_process_group(command: &mut Command) -> &mut Command {
    command.process_group(0)
}

/// Kills the process group of a child started with [`own_process_group`]. Does not reap it.
pub(crate) fn kill_process_group(child: &Child) {
    // SAFETY: own_process_group made the child's PID its exclusive group ID. A negative PID
    // targets only that group; no PID supplied by provider output or user text is accepted here.
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
}

/// Unblocks child-exit signals in the started process only; the caller's mask is unchanged.
///
/// Dispatch workers block SIGCHLD, and Rust workers inherit their caller's mask. Codex needs
/// child-exit delivery during thread setup.
pub(crate) fn unblock_child_exit_signal(command: &mut Command) -> &mut Command {
    // SAFETY: pre_exec runs after fork; these signal operations are async-signal-safe,
    // use initialized stack storage, and do not allocate or acquire application locks.
    unsafe {
        command.pre_exec(|| {
            let mut signals = std::mem::zeroed();
            if libc::sigemptyset(&mut signals) != 0
                || libc::sigaddset(&mut signals, libc::SIGCHLD) != 0
                || libc::sigprocmask(libc::SIG_UNBLOCK, &signals, std::ptr::null_mut()) != 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        })
    }
}

/// The signal that terminated the process, if one did.
pub(crate) fn exit_signal(status: &ExitStatus) -> Option<i32> {
    status.signal()
}
