//! OS-specific fixtures for unit tests: Unix permission bits, signal masks and process checks.
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// Sets the Unix permission bits of `path`.
pub(crate) fn set_mode(path: impl AsRef<Path>, mode: u32) -> io::Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

/// The Unix permission bits (`0o777` mask) of `path`, following links.
pub(crate) fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// Blocks SIGCHLD and SIGUSR1 on the calling thread, like a Dispatch worker.
pub(crate) fn block_child_exit_and_user_signals() {
    // SAFETY: these initialized signal sets affect only the calling thread.
    unsafe {
        let mut mask = std::mem::zeroed();
        assert_eq!(libc::sigemptyset(&mut mask), 0);
        assert_eq!(libc::sigaddset(&mut mask, libc::SIGCHLD), 0);
        assert_eq!(libc::sigaddset(&mut mask, libc::SIGUSR1), 0);
        assert_eq!(
            libc::pthread_sigmask(libc::SIG_BLOCK, &mask, std::ptr::null_mut()),
            0
        );
    }
}

/// Whether SIGCHLD and SIGUSR1 are blocked on the calling thread.
pub(crate) fn child_exit_and_user_signals_blocked() -> (bool, bool) {
    // SAFETY: querying the calling thread's mask writes to a valid signal set.
    unsafe {
        let mut mask = std::mem::zeroed();
        assert_eq!(
            libc::pthread_sigmask(libc::SIG_BLOCK, std::ptr::null(), &mut mask),
            0
        );
        (
            libc::sigismember(&mask, libc::SIGCHLD) == 1,
            libc::sigismember(&mask, libc::SIGUSR1) == 1,
        )
    }
}

/// Whether no process with `pid` exists (signal 0 fails with ESRCH).
pub(crate) fn process_is_gone(pid: i32) -> bool {
    // SAFETY: signal 0 queries existence without sending a signal.
    let status = unsafe { libc::kill(pid, 0) };
    status == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

/// Whether `pid` is no longer an unreaped child of this process (waitpid fails with ECHILD).
pub(crate) fn child_is_reaped(pid: i32) -> bool {
    // SAFETY: WNOHANG checks whether this specific child was reaped, without blocking.
    let status = unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) };
    status == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD)
}

/// Kills and reaps the process group of `pid` if `pid` is still an unreaped child.
pub(crate) fn reap_child_group(pid: i32) {
    // SAFETY: waitpid verifies this is still our unreaped child before signalling its group.
    unsafe {
        if libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) == 0 {
            libc::kill(-pid, libc::SIGKILL);
            libc::waitpid(pid, std::ptr::null_mut(), 0);
        }
    }
}
