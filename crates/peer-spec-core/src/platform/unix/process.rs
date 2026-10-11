//! Process groups behind [`ProcessTree`], the child's signal mask and exit status.
use std::io;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus};

use crate::platform::{ApplicationContainment, ApplicationJobError};

/// A spawned child that leads its own process group, so [`Self::kill`] reaches the child and
/// every descendant that stays in the group.
///
/// Ownership: the tree owns the `Child`; callers reap it through [`Self::child_mut`]. Dropping
/// the tree neither signals nor reaps; owners call [`Self::kill`] and `wait` explicitly.
pub(crate) struct ProcessTree {
    child: Child,
}

impl ProcessTree {
    /// Spawns `command` in a new process group whose ID is the child's PID.
    pub(crate) fn spawn(command: &mut Command) -> io::Result<Self> {
        Ok(Self {
            child: command.process_group(0).spawn()?,
        })
    }

    /// The direct child.
    pub(crate) fn child(&self) -> &Child {
        &self.child
    }

    /// The direct child, for taking pipes, waiting and reaping.
    pub(crate) fn child_mut(&mut self) -> &mut Child {
        &mut self.child
    }

    /// Asks the whole process group to exit with SIGTERM, the graceful step before
    /// [`Self::kill`]; Git, for example, removes its lock files on SIGTERM. Returns whether a
    /// request was sent. Callers send it only while the child is unreaped.
    pub(crate) fn request_exit(&self) -> bool {
        // SAFETY: as for `kill`; SIGTERM only asks the group's processes to exit.
        unsafe { libc::kill(-(self.child.id() as i32), libc::SIGTERM) == 0 }
    }

    /// Kills the whole process group with SIGKILL. Does not reap the child.
    pub(crate) fn kill(&self) {
        // SAFETY: spawn made the child's PID its exclusive group ID. A negative PID targets only
        // that group; no PID supplied by provider output or user text is accepted here.
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGKILL);
        }
    }
}

/// Unix has no job object to hold the application's process tree; see
/// [`ApplicationContainment::NotApplicable`].
pub(crate) fn contain_application_processes() -> Result<ApplicationContainment, ApplicationJobError>
{
    Ok(ApplicationContainment::NotApplicable)
}

/// Unix has no application job to leave; `command` is unchanged.
pub(crate) fn launch_outside_application_job(command: &mut Command) -> &mut Command {
    command
}

/// Where Git is installed outside `PATH`. Unix targets resolve Git from `PATH` only
/// (design §6), so there are none.
pub(crate) fn git_install_locations() -> Vec<PathBuf> {
    Vec::new()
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

/// The running kernel as `<sysname> <release> <version>` from `uname`. A changed kernel can
/// change what the provider's sandbox enforces (SPEC-008 T1.24, DR-07).
pub(crate) fn operating_system_release() -> io::Result<String> {
    // SAFETY: zero is a valid bit pattern for `utsname`, a structure of character arrays.
    let mut name: libc::utsname = unsafe { std::mem::zeroed() };
    // SAFETY: `name` is a live, writable `utsname`.
    if unsafe { libc::uname(&mut name) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let field = |value: &[libc::c_char]| {
        // SAFETY: `uname` NUL-terminates each field within its array.
        unsafe { std::ffi::CStr::from_ptr(value.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    };
    Ok(format!(
        "{} {} {}",
        field(&name.sysname),
        field(&name.release),
        field(&name.version)
    ))
}
